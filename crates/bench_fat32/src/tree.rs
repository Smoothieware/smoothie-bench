//! Directory tree read from a directory descriptor.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, geometry::*, names::*, reader::*, sys::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
// ---- writer ---------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Node {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) directory: bool,
    pub(crate) size: u64,
    pub(crate) mtime: i64,
    pub(crate) children: Vec<Node>,
    pub(crate) short_name: [u8; 11],
    pub(crate) long_name: Vec<u16>,
    pub(crate) needs_long: bool,
    pub(crate) first_cluster: u32,
    pub(crate) cluster_count: u32,
}

impl Node {
    pub(crate) fn entry_count(&self) -> usize {
        1 + if self.needs_long { self.long_name.len().div_ceil(13) } else { 0 }
    }
}

pub(crate) fn scan(dir: RawFd, relative: &str, node: &mut Node, depth: u32) -> Fat32Result {
    if depth > MAX_DEPTH {
        return fail(libc::ELOOP, "directory tree is too deep");
    }
    let mut names = match list_directory(dir) {
        Ok(names) => names,
        Err(errno) => return fail(errno, "cannot list directory"),
    };
    names.sort();
    for name in names {
        let cname = cstring(&name)?;
        let mut info: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid directory descriptor, C string and stat buffer.
        if unsafe { libc::fstatat(dir, cname.as_ptr(), &mut info, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            continue; // vanished
        }
        let mut child = Node {
            path: if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") },
            name,
            mtime: info.st_mtime,
            ..Node::default()
        };
        match info.st_mode & libc::S_IFMT {
            libc::S_IFREG => {
                if info.st_size as u64 > 0xFFFF_FFFF {
                    return fail(libc::EFBIG, format!("file too large for FAT32: {}", child.path));
                }
                child.size = info.st_size as u64;
            }
            libc::S_IFDIR => {
                child.directory = true;
                let Ok(fd) =
                    openat(dir, &child.name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)
                else {
                    continue;
                };
                let path = child.path.clone();
                scan(fd.as_raw_fd(), &path, &mut child, depth + 1)?;
            }
            _ => continue, // symlinks, sockets and devices have no FAT form
        }
        node.children.push(child);
    }
    assign_names(node)
}
