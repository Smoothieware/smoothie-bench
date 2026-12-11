//! Errors, constants and little-endian helpers (copied from smoothie-server smoothie-fat32, AB-06).
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{geometry::*, names::*, reader::*, sys::*, tree::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
pub const MIN_IMAGE_BYTES: u64 = 33 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024 * 1024;

pub(crate) const SECTOR: u32 = 512;
pub(crate) const RESERVED: u32 = 32;
pub(crate) const END_OF_CHAIN: u32 = 0x0FFF_FFFF;
pub(crate) const MIN_CLUSTERS: u32 = 65525;
pub(crate) const MAX_DEPTH: u32 = 32;
pub(crate) const MAX_NAME_UTF16: usize = 255;
pub(crate) const LFN_OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fat32Error {
    pub errno: i32,
    pub message: String,
}

impl std::fmt::Display for Fat32Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (errno {})", self.message, self.errno)
    }
}
impl std::error::Error for Fat32Error {}

pub type Fat32Result<T = ()> = Result<T, Fat32Error>;

pub(crate) fn fail<T>(errno: i32, message: impl Into<String>) -> Fat32Result<T> {
    Err(Fat32Error { errno, message: message.into() })
}
pub(crate) fn os_error(error: &io::Error, fallback: i32) -> i32 {
    error.raw_os_error().unwrap_or(fallback)
}
pub(crate) fn last_errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}
pub(crate) fn io_fail<T>(error: &io::Error, message: impl Into<String>) -> Fat32Result<T> {
    fail(os_error(error, libc::EIO), message)
}

pub(crate) fn put16(p: &mut [u8], v: u32) {
    p[0] = (v & 0xFF) as u8;
    p[1] = ((v >> 8) & 0xFF) as u8;
}
pub(crate) fn put32(p: &mut [u8], v: u32) {
    put16(p, v & 0xFFFF);
    put16(&mut p[2..], v >> 16);
}
pub(crate) fn get16(p: &[u8]) -> u32 {
    u32::from(p[0]) | (u32::from(p[1]) << 8)
}
pub(crate) fn get32(p: &[u8]) -> u32 {
    get16(p) | (get16(&p[2..]) << 16)
}
