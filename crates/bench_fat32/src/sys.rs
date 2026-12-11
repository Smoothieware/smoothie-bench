//! Descriptor helpers (the crate's unsafe module).
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, geometry::*, names::*, reader::*, tree::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
// ---- descriptor helpers ------------------------------------------------------------------------

pub(crate) fn cstring(text: &str) -> Fat32Result<CString> {
    match CString::new(text) {
        Ok(value) => Ok(value),
        Err(_) => fail(libc::EINVAL, format!("name contains a NUL byte: {text}")),
    }
}

pub(crate) fn openat(dir: RawFd, name: &str, flags: i32, mode: u32) -> Result<OwnedFd, i32> {
    let name = CString::new(name).map_err(|_| libc::EINVAL)?;
    // SAFETY: `name` is a valid C string; the descriptor is owned immediately on success.
    let fd = unsafe { libc::openat(dir, name.as_ptr(), flags | libc::O_CLOEXEC, mode) };
    if fd < 0 {
        Err(last_errno())
    } else {
        // SAFETY: openat returned a fresh descriptor that nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

/// Names in a directory (excluding "." and ".."), through a duplicate so the caller's descriptor keeps its position.
pub(crate) fn list_directory(dir: RawFd) -> Result<Vec<String>, i32> {
    // SAFETY: duplicating a descriptor the caller keeps open.
    let duplicate = unsafe { libc::fcntl(dir, libc::F_DUPFD_CLOEXEC, 3) };
    if duplicate < 0 {
        return Err(last_errno());
    }
    // SAFETY: on success fdopendir takes ownership of `duplicate`.
    let stream = unsafe { libc::fdopendir(duplicate) };
    if stream.is_null() {
        let error = last_errno();
        // SAFETY: fdopendir failed, so the descriptor is still ours.
        unsafe { libc::close(duplicate) };
        return Err(error);
    }
    // SAFETY: `stream` is a valid DIR*.
    unsafe { libc::rewinddir(stream) };
    let mut names = Vec::new();
    loop {
        // SAFETY: `stream` is valid until closedir; the entry is only read before the next call.
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            break;
        }
        // SAFETY: d_name is a NUL-terminated string inside the entry.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
        if name != b"." && name != b".." {
            names.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    // SAFETY: closes the stream and its duplicated descriptor.
    unsafe { libc::closedir(stream) };
    Ok(names)
}
