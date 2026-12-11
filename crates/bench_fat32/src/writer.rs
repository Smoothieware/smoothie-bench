//! Volume layout, FAT chains, directory clusters, atomic temp-file write.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, geometry::*, names::*, reader::*, sys::*, tree::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
pub(crate) struct Layout {
    pub(crate) geometry: Geometry,
    pub(crate) next_cluster: u32,
    pub(crate) fat: Vec<u32>,
}

pub(crate) fn allocate(node: &mut Node, root: bool, layout: &mut Layout) -> Fat32Result {
    let cluster_bytes = layout.geometry.cluster_bytes();
    let clusters = if node.directory {
        let entries: usize =
            if root { 1 } else { 2 } + node.children.iter().map(Node::entry_count).sum::<usize>();
        ((entries as u64 * 32).div_ceil(cluster_bytes)).max(1)
    } else {
        node.size.div_ceil(cluster_bytes)
    };
    if clusters + u64::from(layout.next_cluster) - 2 > u64::from(layout.geometry.clusters) {
        return fail(libc::ENOSPC, "the SD image is full");
    }
    node.cluster_count = clusters as u32;
    if clusters > 0 {
        node.first_cluster = layout.next_cluster;
        for i in 0..clusters as u32 {
            layout.fat[(layout.next_cluster + i) as usize] =
                if u64::from(i) + 1 == clusters { END_OF_CHAIN } else { layout.next_cluster + i + 1 };
        }
        layout.next_cluster += clusters as u32;
    }
    if node.directory {
        for child in &mut node.children {
            allocate(child, false, layout)?;
        }
    }
    Ok(())
}

pub(crate) fn short_entry(p: &mut [u8], name: &[u8; 11], attribute: u8, cluster: u32, size: u32, mtime: i64) {
    let (date, time_value) = fat_time(mtime);
    p[..11].copy_from_slice(name);
    p[11] = attribute;
    put16(&mut p[14..], time_value);
    put16(&mut p[16..], date);
    put16(&mut p[18..], date);
    put16(&mut p[20..], cluster >> 16);
    put16(&mut p[22..], time_value);
    put16(&mut p[24..], date);
    put16(&mut p[26..], cluster & 0xFFFF);
    put32(&mut p[28..], size);
}

pub(crate) fn write_nodes(
    out: &File,
    root_fd: RawFd,
    node: &Node,
    root: bool,
    parent_cluster: u32,
    layout: &Layout,
) -> Fat32Result {
    let g = &layout.geometry;
    if node.directory {
        let mut bytes = vec![0u8; node.cluster_count as usize * g.cluster_bytes() as usize];
        let mut at = 0usize;
        if root {
            short_entry(&mut bytes[at..], b"SMOOTHIE   ", 0x08, 0, 0, 0);
            at += 32;
        } else {
            let mut dot = [b' '; 11];
            let mut dotdot = [b' '; 11];
            dot[0] = b'.';
            dotdot[0] = b'.';
            dotdot[1] = b'.';
            short_entry(&mut bytes[at..], &dot, 0x10, node.first_cluster, 0, node.mtime);
            at += 32;
            short_entry(&mut bytes[at..], &dotdot, 0x10, parent_cluster, 0, node.mtime);
            at += 32;
        }
        for child in &node.children {
            if child.needs_long {
                let checksum = short_checksum(&child.short_name);
                let pieces = child.long_name.len().div_ceil(13);
                for piece in (0..pieces).rev() {
                    let e = &mut bytes[at..at + 32];
                    e[0] = (piece + 1) as u8 | if piece + 1 == pieces { 0x40 } else { 0 };
                    e[11] = 0x0F;
                    e[13] = checksum;
                    for (k, offset) in LFN_OFFSETS.iter().enumerate() {
                        let index = piece * 13 + k;
                        let unit = match index.cmp(&child.long_name.len()) {
                            std::cmp::Ordering::Less => u32::from(child.long_name[index]),
                            std::cmp::Ordering::Equal => 0,
                            std::cmp::Ordering::Greater => 0xFFFF,
                        };
                        put16(&mut e[*offset..], unit);
                    }
                    at += 32;
                }
            }
            short_entry(
                &mut bytes[at..],
                &child.short_name,
                if child.directory { 0x10 } else { 0x20 },
                child.first_cluster,
                if child.directory { 0 } else { child.size as u32 },
                child.mtime,
            );
            at += 32;
        }
        if let Err(error) = out.write_all_at(&bytes, g.cluster_offset(node.first_cluster)) {
            return io_fail(&error, "cannot write directory data");
        }
        for child in &node.children {
            write_nodes(out, root_fd, child, false, if root { 0 } else { node.first_cluster }, layout)?;
        }
        return Ok(());
    }
    if node.size == 0 {
        return Ok(());
    }
    let fd = match openat(root_fd, &node.path, libc::O_RDONLY | libc::O_NOFOLLOW, 0) {
        Ok(fd) => fd,
        Err(errno) => return fail(errno, format!("cannot read {}", node.path)),
    };
    let mut file = File::from(fd);
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    while done < node.size {
        let want = buffer.len().min((node.size - done) as usize);
        let got = match file.read(&mut buffer[..want]) {
            Ok(0) => break, // the file shrank since the scan; the remainder stays zero
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return io_fail(&error, format!("cannot read {}", node.path)),
        };
        if let Err(error) = out.write_all_at(&buffer[..got], g.cluster_offset(node.first_cluster) + done) {
            return io_fail(&error, "cannot write file data");
        }
        done += got as u64;
    }
    Ok(())
}

pub(crate) struct TempFile {
    pub(crate) path: PathBuf,
    pub(crate) keep: bool,
}
impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(crate) fn write_volume(image_path: &str, size_bytes: u64, tree: Option<RawFd>) -> Fat32Result {
    let Some(geometry) = plan_geometry(size_bytes) else {
        return fail(libc::EINVAL, "SD image size must be between 33 MiB and 64 GiB");
    };
    let mut layout = Layout { geometry, next_cluster: 2, fat: vec![0; geometry.clusters as usize + 2] };
    layout.fat[0] = 0x0FFF_FFF8;
    layout.fat[1] = END_OF_CHAIN;
    let mut root = Node { directory: true, ..Node::default() };
    if let Some(fd) = tree {
        scan(fd, "", &mut root, 0)?;
    }
    allocate(&mut root, true, &mut layout)?;

    let temp_path = format!("{image_path}.tmp");
    let mut temp = TempFile { path: PathBuf::from(&temp_path), keep: false };
    let cpath = cstring(&temp_path)?;
    // SAFETY: valid C string; the descriptor is wrapped immediately.
    let raw = unsafe {
        libc::open(
            cpath.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if raw < 0 {
        return fail(last_errno(), format!("cannot create {temp_path}"));
    }
    // SAFETY: `raw` is a fresh descriptor owned only here.
    let out = unsafe { File::from_raw_fd(raw) };
    if let Err(error) = out.set_len(size_bytes) {
        return io_fail(&error, "cannot size the image");
    }
    let now = unsafe { libc::time(std::ptr::null_mut()) } as u32;
    let boot = boot_sector(&layout.geometry, now ^ 0x534D_4F4F);
    let info = fsinfo_sector(layout.geometry.clusters - (layout.next_cluster - 2), layout.next_cluster);
    let mut table = vec![0u8; layout.geometry.fat_sectors as usize * SECTOR as usize];
    for (i, value) in layout.fat.iter().enumerate() {
        put32(&mut table[i * 4..], *value);
    }
    let sector = u64::from(SECTOR);
    let fat_offset = u64::from(RESERVED) * sector;
    let second_fat = u64::from(RESERVED + layout.geometry.fat_sectors) * sector;
    let header = out
        .write_all_at(&boot, 0)
        .and_then(|()| out.write_all_at(&info, sector))
        .and_then(|()| out.write_all_at(&boot, 6 * sector))
        .and_then(|()| out.write_all_at(&info, 7 * sector))
        .and_then(|()| out.write_all_at(&table, fat_offset))
        .and_then(|()| out.write_all_at(&table, second_fat));
    if let Err(error) = header {
        return io_fail(&error, "cannot write the volume header");
    }
    write_nodes(&out, tree.unwrap_or(-1), &root, true, 0, &layout)?;
    if let Err(error) = out.sync_all() {
        return io_fail(&error, "cannot flush the image");
    }
    if let Err(error) = std::fs::rename(&temp_path, image_path) {
        return io_fail(&error, format!("cannot replace {image_path}"));
    }
    temp.keep = true;
    Ok(())
}
