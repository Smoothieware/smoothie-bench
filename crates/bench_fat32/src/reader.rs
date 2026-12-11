//! Image extraction into a directory descriptor.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, geometry::*, names::*, sys::*, tree::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
// ---- reader ---------------------------------------------------------------------------------------

pub(crate) struct Volume {
    pub(crate) file: File,
    pub(crate) geometry: Geometry,
    pub(crate) fat: Vec<u32>,
    pub(crate) root_cluster: u32,
}

pub(crate) fn open_volume(path: &str) -> Fat32Result<Volume> {
    let cpath = cstring(path)?;
    // SAFETY: valid C string; the descriptor is wrapped immediately.
    let raw = unsafe { libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if raw < 0 {
        return fail(last_errno(), format!("cannot open image {path}"));
    }
    // SAFETY: `raw` is a fresh descriptor owned only here.
    let file = unsafe { File::from_raw_fd(raw) };
    let mut boot = [0u8; SECTOR as usize];
    if let Err(error) = file.read_exact_at(&mut boot, 0) {
        return io_fail(&error, "cannot read the image boot sector");
    }
    let bytes_per_sector = get16(&boot[11..]);
    let spc = u32::from(boot[13]);
    let reserved = get16(&boot[14..]);
    let fats = boot[16];
    let total = get32(&boot[32..]);
    let fat_sectors = get32(&boot[36..]);
    if boot[510] != 0x55
        || boot[511] != 0xAA
        || bytes_per_sector != SECTOR
        || spc == 0
        || !spc.is_power_of_two()
        || spc > 128
        || reserved != RESERVED
        || fats != 2
        || get16(&boot[17..]) != 0
        || get16(&boot[22..]) != 0
        || total == 0
        || fat_sectors == 0
        || &boot[82..90] != b"FAT32   "
    {
        return fail(libc::EINVAL, "not a FAT32 image with 512-byte sectors");
    }
    if u64::from(reserved) + 2 * u64::from(fat_sectors) >= u64::from(total) {
        return fail(libc::EINVAL, "corrupt FAT32 geometry");
    }
    let clusters = (total - reserved - 2 * fat_sectors) / spc;
    if clusters < MIN_CLUSTERS || (u64::from(clusters) + 2) * 4 > u64::from(fat_sectors) * u64::from(SECTOR) {
        return fail(libc::EINVAL, "not a FAT32 volume (cluster count out of range)");
    }
    match file.metadata() {
        Ok(meta) if meta.len() >= u64::from(total) * u64::from(SECTOR) => {}
        _ => return fail(libc::EINVAL, "the image file is shorter than its volume"),
    }
    let geometry = Geometry { total_sectors: total, sectors_per_cluster: spc, fat_sectors, clusters };
    let root_cluster = get32(&boot[44..]);
    if root_cluster < 2 || root_cluster >= clusters + 2 {
        return fail(libc::EINVAL, "corrupt root directory cluster");
    }
    let mut table = vec![0u8; (clusters as usize + 2) * 4];
    if let Err(error) = file.read_exact_at(&mut table, u64::from(reserved) * u64::from(SECTOR)) {
        return io_fail(&error, "cannot read the allocation table");
    }
    let fat = table.chunks_exact(4).map(|chunk| get32(chunk) & 0x0FFF_FFFF).collect();
    Ok(Volume { file, geometry, fat, root_cluster })
}

/// Follows a cluster chain, handing each cluster's bytes to `sink` (which returns false to stop early).
pub(crate) fn walk_chain(volume: &Volume, first: u32, mut sink: impl FnMut(&[u8]) -> bool) -> Fat32Result {
    let mut buffer = vec![0u8; volume.geometry.cluster_bytes() as usize];
    let mut cluster = first;
    for _ in 0..=volume.geometry.clusters {
        if cluster < 2 || cluster >= volume.geometry.clusters + 2 {
            return fail(libc::EINVAL, "corrupt cluster chain");
        }
        if let Err(error) = volume.file.read_exact_at(&mut buffer, volume.geometry.cluster_offset(cluster)) {
            return io_fail(&error, "cannot read image data");
        }
        if !sink(&buffer) {
            return Ok(());
        }
        let next = volume.fat[cluster as usize];
        if next >= 0x0FFF_FFF8 {
            return Ok(());
        }
        cluster = next;
    }
    fail(libc::EINVAL, "cluster chain loops")
}

pub(crate) fn safe_output_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\0')
}

pub(crate) fn set_times(fd: RawFd, stamp: i64) {
    let spec = libc::timespec { tv_sec: stamp as libc::time_t, tv_nsec: 0 };
    let times = [spec, spec];
    // SAFETY: `times` holds two valid timespecs.
    unsafe { libc::futimens(fd, times.as_ptr()) };
}

pub(crate) fn extract_directory(
    volume: &Volume,
    cluster: u32,
    out: RawFd,
    depth: u32,
    budget: &mut usize,
) -> Fat32Result {
    if depth > MAX_DEPTH {
        return fail(libc::ELOOP, "image directory tree is too deep");
    }
    let mut data: Vec<u8> = Vec::new();
    walk_chain(volume, cluster, |bytes| {
        data.extend_from_slice(bytes);
        data.len() < (64 << 20)
    })?;
    let mut pieces: Vec<Vec<u16>> = vec![Vec::new(); 21];
    let mut piece_count = 0usize;
    let mut expected_checksum: i32 = -1;
    let mut at = 0usize;
    while at + 32 <= data.len() {
        let e = &data[at..at + 32];
        at += 32;
        if e[0] == 0 {
            break;
        }
        if e[0] == 0xE5 {
            piece_count = 0;
            expected_checksum = -1;
            continue;
        }
        if e[11] == 0x0F {
            let ord = usize::from(e[0] & 0x3F);
            if ord == 0 || ord > 20 {
                piece_count = 0;
                expected_checksum = -1;
                continue;
            }
            if e[0] & 0x40 != 0 {
                piece_count = ord;
                expected_checksum = i32::from(e[13]);
                for piece in &mut pieces {
                    piece.clear();
                }
            } else if ord > piece_count || i32::from(e[13]) != expected_checksum {
                piece_count = 0;
                expected_checksum = -1;
                continue;
            }
            pieces[ord - 1] = LFN_OFFSETS.iter().map(|offset| get16(&e[*offset..]) as u16).collect();
            continue;
        }
        if e[11] & 0x08 != 0 {
            piece_count = 0;
            expected_checksum = -1;
            continue;
        }
        let mut base: Vec<u8> = e[..8].to_vec();
        let mut ext: Vec<u8> = e[8..11].to_vec();
        while base.last() == Some(&b' ') {
            base.pop();
        }
        while ext.last() == Some(&b' ') {
            ext.pop();
        }
        if base.is_empty() || base == b"." || base == b".." {
            piece_count = 0;
            expected_checksum = -1;
            continue;
        }
        if base[0] == 0x05 {
            base[0] = 0xE5;
        }
        if e[12] & 0x08 != 0 {
            base.make_ascii_lowercase();
        }
        if e[12] & 0x10 != 0 {
            ext.make_ascii_lowercase();
        }
        let mut name_bytes = base;
        if !ext.is_empty() {
            name_bytes.push(b'.');
            name_bytes.extend_from_slice(&ext);
        }
        let mut name = String::from_utf8_lossy(&name_bytes).into_owned();
        if piece_count > 0 && expected_checksum == i32::from(short_checksum(e)) {
            let mut joined: Vec<u16> = pieces[..piece_count].iter().flatten().copied().collect();
            if let Some(end) = joined.iter().position(|unit| *unit == 0) {
                joined.truncate(end);
            }
            match utf16_to_utf8(&joined) {
                Some(text) => name = text,
                None => return fail(libc::EINVAL, "image holds an invalid long file name"),
            }
        }
        piece_count = 0;
        expected_checksum = -1;
        if !safe_output_name(&name) {
            return fail(libc::EINVAL, "image holds an unsafe file name");
        }
        if *budget == 0 {
            return fail(libc::EFBIG, "image holds too many entries");
        }
        *budget -= 1;
        let first = get16(&e[26..]) | (get16(&e[20..]) << 16);
        let size = get32(&e[28..]);
        let stamp = unix_time(get16(&e[24..]), get16(&e[22..]));
        if e[11] & 0x10 != 0 {
            let cname = cstring(&name)?;
            // SAFETY: valid directory descriptor and C string.
            if unsafe { libc::mkdirat(out, cname.as_ptr(), 0o700) } != 0 {
                return fail(last_errno(), format!("cannot create directory {name}"));
            }
            let child = match openat(out, &name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0) {
                Ok(fd) => fd,
                Err(errno) => return fail(errno, format!("cannot open directory {name}")),
            };
            extract_directory(volume, first, child.as_raw_fd(), depth + 1, budget)?;
            set_times(child.as_raw_fd(), stamp);
            continue;
        }
        let file_fd =
            match openat(out, &name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW, 0o600)
            {
                Ok(fd) => fd,
                Err(errno) => return fail(errno, format!("cannot create {name}")),
            };
        let file = File::from(file_fd);
        if size > 0 {
            if first == 0 {
                return fail(libc::EINVAL, format!("file {name} has no data"));
            }
            let mut remaining = u64::from(size);
            let mut write_error: Option<Fat32Error> = None;
            let mut written_total = 0u64;
            walk_chain(volume, first, |bytes| {
                let take = (bytes.len() as u64).min(remaining) as usize;
                if let Err(error) = file.write_all_at(&bytes[..take], written_total) {
                    write_error = Some(Fat32Error {
                        errno: os_error(&error, libc::EIO),
                        message: format!("cannot write {name}"),
                    });
                    return false;
                }
                written_total += take as u64;
                remaining -= take as u64;
                remaining > 0
            })?;
            if let Some(error) = write_error {
                return Err(error);
            }
            if remaining > 0 {
                return fail(libc::EINVAL, format!("file {name} is truncated in the image"));
            }
        }
        set_times(file.as_raw_fd(), stamp);
    }
    Ok(())
}
