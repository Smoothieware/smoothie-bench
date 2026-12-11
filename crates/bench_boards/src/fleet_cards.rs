//! Checks that the SD directories opened for a fleet do not overlap.
use crate::fleet::{stat_of, InstanceLaunch};
use std::os::fd::RawFd;

type DirectoryIdentity = (u64, u64);

pub(crate) fn identity_of(info: &libc::stat) -> DirectoryIdentity {
    (info.st_dev, info.st_ino)
}

/// Walks from the opened card up to the filesystem root, collecting each directory's identity.
fn directory_ancestry(descriptor: RawFd) -> Option<Vec<DirectoryIdentity>> {
    // SAFETY: duplicating a descriptor the caller keeps open.
    let mut current = unsafe { libc::fcntl(descriptor, libc::F_DUPFD_CLOEXEC, 0) };
    if current < 0 {
        return None;
    }
    let mut ancestry = Vec::new();
    for _ in 0..4096 {
        let Ok(info) = stat_of(current) else { break };
        if info.st_mode & libc::S_IFMT != libc::S_IFDIR {
            break;
        }
        let identity = identity_of(&info);
        ancestry.push(identity);
        // SAFETY: valid descriptor and C string.
        let parent = unsafe {
            libc::openat(current, c"..".as_ptr(), libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        };
        if parent < 0 {
            break;
        }
        let parent_info = stat_of(parent);
        let Ok(parent_info) = parent_info else {
            // SAFETY: closing the descriptor opened above.
            unsafe { libc::close(parent) };
            break;
        };
        // SAFETY: closing the previous descriptor, which this function owns.
        unsafe { libc::close(current) };
        current = parent;
        if identity == identity_of(&parent_info) {
            // SAFETY: closing the descriptor owned here.
            unsafe { libc::close(current) };
            return Some(ancestry);
        }
    }
    // SAFETY: closing the descriptor owned here.
    unsafe { libc::close(current) };
    None
}

pub(crate) fn validate_card_descriptors(instances: &[InstanceLaunch]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut ancestors: Vec<Vec<DirectoryIdentity>> = Vec::new();
    for instance in instances {
        let Some(policy) = &instance.filesystem else {
            continue;
        };
        let Some(current) = directory_ancestry(policy.sd_root_fd) else {
            errors.push(format!("cannot inspect SD directory for instance: {}", instance.instance.id));
            continue;
        };
        for previous in &ancestors {
            if current.iter().any(|entry| *entry == previous[0])
                || previous.iter().any(|entry| *entry == current[0])
            {
                errors.push(format!("overlapping opened SD directories: {}", instance.instance.id));
            }
        }
        ancestors.push(current);
    }
    errors
}
