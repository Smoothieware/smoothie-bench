//! Shared-memory primitives of the tile store (plan 04 WP-34): sealed memfd creation and mappings with atomic
//! and volatile accessors. This module and its two users (the store writer and reader) are the only places of
//! the crate allowed to use `unsafe`; every block states why it is sound.
#![allow(unsafe_code)]

use crate::error::WorkpieceError;
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};

fn os_error(what: &str) -> WorkpieceError {
    WorkpieceError::Store(format!("{what}: {}", std::io::Error::last_os_error()))
}

/// Creates a memfd of `len` bytes named `name` (close-on-exec, sealable).
pub fn create_memfd(name: &str, len: usize) -> Result<OwnedFd, WorkpieceError> {
    let c_name = CString::new(name).map_err(|_| WorkpieceError::Store("memfd name contains NUL".into()))?;
    // SAFETY: `c_name` is a valid NUL-terminated string that outlives the call; the flags are valid.
    let fd = unsafe { libc::memfd_create(c_name.as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
    if fd < 0 {
        return Err(os_error("memfd_create"));
    }
    // SAFETY: `fd` was just returned by memfd_create and is owned by nobody else.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: plain syscall on a descriptor we own.
    if unsafe { libc::ftruncate(owned.as_raw_fd(), len as libc::off_t) } != 0 {
        return Err(os_error("ftruncate"));
    }
    Ok(owned)
}

/// Seals a memfd against shrinking and growing (spec 04 4.23.2).
pub fn seal_size(fd: &OwnedFd) -> Result<(), WorkpieceError> {
    // SAFETY: plain fcntl on a descriptor we own; the seal flags are valid.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_ADD_SEALS, libc::F_SEAL_SHRINK | libc::F_SEAL_GROW) } != 0
    {
        return Err(os_error("F_ADD_SEALS"));
    }
    Ok(())
}

/// Size of the file behind `fd`.
pub fn fd_len(fd: RawFd) -> Result<usize, WorkpieceError> {
    // SAFETY: `stat` is plain data; zeroed is a valid initial value and fstat fills it.
    let mut info: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid, writable stat buffer.
    if unsafe { libc::fstat(fd, &raw mut info) } != 0 {
        return Err(os_error("fstat"));
    }
    Ok(info.st_size as usize)
}

/// A shared mapping of a whole memfd.
#[derive(Debug)]
pub struct Mapping {
    ptr: *mut u8,
    len: usize,
    writable: bool,
}

// SAFETY: the mapping is plain shared memory; all concurrent access goes through atomics or volatile copies
// verified by seqlocks, so sharing the pointer between threads is no different from sharing it between
// processes, which the protocol is designed for.
unsafe impl Send for Mapping {}
// SAFETY: see `Send`; `&Mapping` only exposes atomics and volatile reads, and writes need `&mut` or atomics.
unsafe impl Sync for Mapping {}

impl Mapping {
    /// Maps all of `fd`, read-write or read-only.
    pub fn new(fd: RawFd, writable: bool) -> Result<Self, WorkpieceError> {
        let len = fd_len(fd)?;
        if len == 0 {
            return Err(WorkpieceError::Store("cannot map an empty memfd".into()));
        }
        let prot = if writable { libc::PROT_READ | libc::PROT_WRITE } else { libc::PROT_READ };
        // SAFETY: a fresh shared mapping of a descriptor of `len` bytes; the kernel picks the address. The size
        // is sealed (or owned by the writer, which never shrinks it), so the mapping never outlives its pages.
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, prot, libc::MAP_SHARED, fd, 0) };
        if ptr == libc::MAP_FAILED {
            return Err(os_error("mmap"));
        }
        Ok(Self { ptr: ptr.cast(), len, writable })
    }

    /// Mapped length.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the mapping is empty (never: mappings of empty files are refused).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn check(&self, offset: usize, len: usize, align: usize) {
        assert!(
            offset.is_multiple_of(align) && offset.checked_add(len).is_some_and(|end| end <= self.len),
            "shared-memory access out of range"
        );
    }

    /// The `u32` at `offset` as an atomic.
    #[must_use]
    pub fn atomic_u32(&self, offset: usize) -> &AtomicU32 {
        self.check(offset, 4, 4);
        // SAFETY: in range and 4-aligned (checked; the mapping is page-aligned); the memory lives as long as
        // `self`; AtomicU32 has the layout of u32 and any bit pattern is valid.
        #[allow(clippy::cast_ptr_alignment)] // alignment checked above
        unsafe {
            &*self.ptr.add(offset).cast::<AtomicU32>()
        }
    }

    /// The `u64` at `offset` as an atomic.
    #[must_use]
    pub fn atomic_u64(&self, offset: usize) -> &AtomicU64 {
        self.check(offset, 8, 8);
        // SAFETY: as `atomic_u32`, 8-aligned.
        #[allow(clippy::cast_ptr_alignment)] // alignment checked above
        unsafe {
            &*self.ptr.add(offset).cast::<AtomicU64>()
        }
    }

    /// Copies the byte-sized atomic fields of a directory entry under its seqlock.
    pub(crate) fn read_atomic_bytes(&self, offset: usize, out: &mut [u8]) {
        self.check(offset, out.len(), 1);
        for (i, byte) in out.iter_mut().enumerate() {
            // SAFETY: checked range. AtomicU8 has the layout of u8; this range excludes the u32 sequence.
            let field = unsafe { &*self.ptr.add(offset + i).cast::<AtomicU8>() };
            *byte = field.load(Ordering::Relaxed);
        }
    }

    /// Updates the byte-sized atomic fields of a directory entry under its seqlock.
    pub(crate) fn write_atomic_bytes(&self, offset: usize, data: &[u8]) {
        assert!(self.writable, "write to a read-only mapping");
        self.check(offset, data.len(), 1);
        for (i, &byte) in data.iter().enumerate() {
            // SAFETY: checked writable range of u8 atomic fields, excluding the u32 sequence.
            let field = unsafe { &*self.ptr.add(offset + i).cast::<AtomicU8>() };
            field.store(byte, Ordering::Relaxed);
        }
    }

    /// Copies `out.len()` bytes from `offset` (volatile: another process may be writing; callers validate the
    /// copy with a seqlock or the epoch rule).
    pub fn read(&self, offset: usize, out: &mut [u8]) {
        self.check(offset, out.len(), 1);
        for (i, byte) in out.iter_mut().enumerate() {
            // SAFETY: in range (checked); volatile byte reads of shared memory are always valid values.
            *byte = unsafe { std::ptr::read_volatile(self.ptr.add(offset + i)) };
        }
    }

    /// Writes `data` at `offset` (writer only; readers never see the range until it is published).
    pub fn write(&self, offset: usize, data: &[u8]) {
        assert!(self.writable, "write to a read-only mapping");
        self.check(offset, data.len(), 1);
        for (i, byte) in data.iter().enumerate() {
            // SAFETY: in range (checked) of a writable mapping; volatile so the compiler keeps every store.
            unsafe { std::ptr::write_volatile(self.ptr.add(offset + i), *byte) };
        }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: unmaps exactly the region mapped in `new`; no reference into it can outlive `self`.
        unsafe { libc::munmap(self.ptr.cast(), self.len) };
    }
}

/// Whether process `pid` is alive (signal 0 probe).
#[must_use]
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: signal 0 performs only the permission and existence check.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Duplicates a raw descriptor into an owned one (receiving side of `SCM_RIGHTS`).
pub fn dup_fd(fd: RawFd) -> Result<OwnedFd, WorkpieceError> {
    // SAFETY: F_DUPFD_CLOEXEC returns a fresh descriptor we own, or -1.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Err(os_error("dup"));
    }
    // SAFETY: `copy` is a fresh descriptor owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}
