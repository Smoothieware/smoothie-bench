//! Persistent per-board MAC (port of `board_identity.cpp` and `fleet_identity.cpp`).

use crate::mac::{format_mac, parse_local_mac, MacAddress};
use crate::validation::{validate_fleet, validate_fleet_structure, InstanceDefinition};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

fn open_at(dir: RawFd, name: &str, flags: i32, mode: u32) -> Result<OwnedFd, i32> {
    let name = std::ffi::CString::new(name).map_err(|_| libc::EINVAL)?;
    // SAFETY: valid directory descriptor and C string; the result is owned immediately.
    let fd = unsafe { libc::openat(dir, name.as_ptr(), flags | libc::O_CLOEXEC, mode) };
    if fd < 0 {
        Err(errno())
    } else {
        // SAFETY: openat returned a fresh descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn random_mac() -> Result<MacAddress, i32> {
    let mut mac = [0u8; 6];
    let mut offset = 0;
    while offset < mac.len() {
        // SAFETY: writes at most the remaining bytes of `mac`.
        let count = unsafe { libc::getrandom(mac[offset..].as_mut_ptr().cast(), mac.len() - offset, 0) };
        if count < 0 && errno() == libc::EINTR {
            continue;
        }
        if count <= 0 {
            return Err(if count < 0 { errno() } else { libc::EIO });
        }
        offset += count as usize;
    }
    mac[0] = (mac[0] | 2) & 0xfe;
    Ok(mac)
}

fn read_mac(fd: OwnedFd) -> Result<MacAddress, i32> {
    let mut file = File::from(fd);
    let meta = file.metadata().map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
    use std::os::unix::fs::MetadataExt;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() != 18 {
        return Err(libc::EINVAL);
    }
    let mut text = [0u8; 18];
    file.read_exact(&mut text).map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
    if text[17] != b'\n' {
        return Err(libc::EINVAL);
    }
    std::str::from_utf8(&text[..17]).ok().and_then(parse_local_mac).ok_or(libc::EINVAL)
}

/// Loads `mac` from the state directory, creating a random locally administered one on first use (under an exclusive lock).
pub fn load_or_create_board_mac(state_directory: RawFd) -> Result<MacAddress, i32> {
    let directory = open_at(state_directory, ".", libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)?;
    // SAFETY: locking a descriptor owned here; the lock is released when it closes.
    while unsafe { libc::flock(directory.as_raw_fd(), libc::LOCK_EX) } < 0 {
        if errno() != libc::EINTR {
            return Err(errno());
        }
    }
    match open_at(directory.as_raw_fd(), "mac", libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK, 0) {
        Ok(existing) => return read_mac(existing),
        Err(error) if error != libc::ENOENT => return Err(error),
        Err(_) => {}
    }
    let mac = random_mac()?;
    let created = open_at(
        directory.as_raw_fd(),
        "mac",
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
        0o600,
    )?;
    let mut file = File::from(created);
    file.write_all(format!("{}\n", format_mac(&mac)).as_bytes())
        .map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
    file.sync_all().map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
    // SAFETY: syncing the directory descriptor owned here.
    if unsafe { libc::fsync(directory.as_raw_fd()) } < 0 {
        return Err(errno());
    }
    Ok(mac)
}

pub struct IdentityInput {
    pub definition: InstanceDefinition,
    pub state_directory_fd: RawFd,
}

/// Fills in each definition's MAC from its state directory, then validates the whole fleet.
pub fn prepare_fleet_identities(input: &[IdentityInput]) -> Result<Vec<InstanceDefinition>, Vec<String>> {
    let mut definitions: Vec<InstanceDefinition> = input.iter().map(|item| item.definition.clone()).collect();
    let mut errors: Vec<String> = input
        .iter()
        .filter(|item| !item.definition.mac.is_empty())
        .map(|item| format!("persisted identity requires an empty configured MAC: {}", item.definition.id))
        .collect();
    errors.extend(validate_fleet_structure(&definitions));
    if !errors.is_empty() {
        return Err(errors);
    }
    for (index, item) in input.iter().enumerate() {
        match load_or_create_board_mac(item.state_directory_fd) {
            Ok(mac) => definitions[index].mac = format_mac(&mac),
            Err(error) => {
                return Err(vec![format!("cannot load board MAC for {}: {error}", item.definition.id)])
            }
        }
    }
    let errors = validate_fleet(&definitions);
    if errors.is_empty() {
        Ok(definitions)
    } else {
        Err(errors)
    }
}
