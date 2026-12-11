//! FAT32 SD-card images: format an empty volume, pack a directory tree into an image, unpack an
//! image into an empty directory (copied from smoothie-server's smoothie-fat32, plan 13 AB-06).
//!
//! Directory trees are addressed by an open directory descriptor and read with `openat`/`O_NOFOLLOW`,
//! so a symlink inside the tree can never lead outside it.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic, clippy::all)]

mod common;
mod geometry;
mod names;
mod reader;
mod sys;
mod tree;
mod writer;

use common::*;
pub use common::{Fat32Error, Fat32Result, MAX_IMAGE_BYTES, MIN_IMAGE_BYTES};
use reader::*;
use std::os::fd::RawFd;
use sys::*;
use writer::*;

// ---- public API ---------------------------------------------------------------------------------------

/// Creates (or atomically replaces) `image_path` with an empty FAT32 volume of `size_bytes`.
pub fn format_image(image_path: &str, size_bytes: u64) -> Fat32Result {
    write_volume(image_path, size_bytes, None)
}

/// Rewrites the existing image at `image_path`, keeping its size, so it holds exactly the tree under `directory_fd`.
pub fn write_tree(image_path: &str, directory_fd: RawFd) -> Fat32Result {
    let size = {
        let volume = open_volume(image_path)?;
        match volume.file.metadata() {
            Ok(meta) => meta.len(),
            Err(error) => return io_fail(&error, "cannot inspect image"),
        }
    };
    write_volume(image_path, size, Some(directory_fd))
}

/// Unpacks the image into the empty directory `directory_fd`; never merges into or overwrites existing files.
pub fn extract_image(image_path: &str, directory_fd: RawFd) -> Fat32Result {
    match list_directory(directory_fd) {
        Ok(names) if !names.is_empty() => return fail(libc::ENOTEMPTY, "the target directory is not empty"),
        Ok(_) => {}
        Err(errno) => return fail(errno, "cannot read the target directory"),
    }
    let volume = open_volume(image_path)?;
    let mut budget = 200_000usize;
    extract_directory(&volume, volume.root_cluster, directory_fd, 0, &mut budget)
}
