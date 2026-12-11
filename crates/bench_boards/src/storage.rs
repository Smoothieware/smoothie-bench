//! Private per-board storage under the fleet root (port of `fleet_storage.cpp`): `boardN/{sd,state}`, each board
//! folder locked exclusively, so boards of one root start and stop independently.

use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

pub struct FleetStorage {
    // Held open only to keep the board directories pinned and locked until the fleet is dropped.
    #[allow(dead_code)]
    root: OwnedFd,
    #[allow(dead_code)]
    boards: Vec<OwnedFd>,
    cards: Vec<OwnedFd>,
    states: Vec<OwnedFd>,
}

impl FleetStorage {
    pub fn card_fds(&self) -> Vec<RawFd> {
        self.cards.iter().map(AsRawFd::as_raw_fd).collect()
    }
    pub fn state_fds(&self) -> Vec<RawFd> {
        self.states.iter().map(AsRawFd::as_raw_fd).collect()
    }
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

fn check_private(fd: &OwnedFd) -> Result<(), i32> {
    let mut info: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid descriptor and stat buffer.
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut info) } < 0 {
        return Err(errno());
    }
    // SAFETY: geteuid has no preconditions.
    if info.st_uid != unsafe { libc::geteuid() } || info.st_mode & 0o077 != 0 {
        return Err(libc::EACCES);
    }
    Ok(())
}

fn private_directory(parent: RawFd, name: &str) -> Result<OwnedFd, i32> {
    let name = CString::new(name).map_err(|_| libc::EINVAL)?;
    // SAFETY: valid descriptor and C string; the result is owned immediately.
    unsafe {
        if libc::mkdirat(parent, name.as_ptr(), 0o700) != 0 && errno() != libc::EEXIST {
            return Err(errno());
        }
        let fd = libc::openat(
            parent,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        );
        if fd < 0 {
            return Err(errno());
        }
        let owned = OwnedFd::from_raw_fd(fd);
        check_private(&owned)?;
        Ok(owned)
    }
}

/// Opens (creating as needed) the storage of the boards `indices` below `root`; fails with `EWOULDBLOCK` if
/// another supervisor holds one of them.
pub fn open_fleet_storage(root: &str, indices: &[u16]) -> Result<FleetStorage, i32> {
    if indices.is_empty() || indices.len() > 256 || !root.starts_with('/') || root.contains('\0') {
        return Err(libc::EINVAL);
    }
    let cpath = CString::new(root).map_err(|_| libc::EINVAL)?;
    // SAFETY: valid C string; the result is owned immediately.
    let raw = unsafe {
        libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if raw < 0 {
        return Err(errno());
    }
    // SAFETY: fresh descriptor.
    let root_fd = unsafe { OwnedFd::from_raw_fd(raw) };
    check_private(&root_fd)?;
    let mut storage =
        FleetStorage { root: root_fd, boards: Vec::new(), cards: Vec::new(), states: Vec::new() };
    for index in indices {
        let board = private_directory(storage.root.as_raw_fd(), &format!("board{index}"))?;
        // SAFETY: locking a descriptor owned here (and held as long as the storage).
        if unsafe { libc::flock(board.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
            return Err(errno());
        }
        let card = private_directory(board.as_raw_fd(), "sd")?;
        let state = private_directory(board.as_raw_fd(), "state")?;
        storage.boards.push(board);
        storage.cards.push(card);
        storage.states.push(state);
    }
    Ok(storage)
}
