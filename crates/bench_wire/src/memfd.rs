//! Sealed file descriptors for bulk payloads sent through the control socket.
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::ptr::NonNull;

const SEALS: libc::c_int = libc::F_SEAL_WRITE | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;

/// Take ownership of descriptors returned by one receive operation.
pub(crate) fn received_fds(fds: Vec<RawFd>) -> Vec<OwnedFd> {
    fds.into_iter()
        .map(|fd| {
            // SAFETY: ControlChannel uses this only for its SCM_RIGHTS receive, which transfers ownership once.
            #[allow(unsafe_code)]
            unsafe {
                OwnedFd::from_raw_fd(fd)
            }
        })
        .collect()
}

/// Store bytes in an immutable anonymous file.
pub fn seal(name: &std::ffi::CStr, bytes: &[u8]) -> io::Result<OwnedFd> {
    seal_parts(name, [bytes])
}

/// Store consecutive attachments in one immutable anonymous file.
pub fn seal_parts<'a>(
    name: &std::ffi::CStr,
    parts: impl IntoIterator<Item = &'a [u8]>,
) -> io::Result<OwnedFd> {
    // SAFETY: name is NUL terminated, and a successful return gives us one owned descriptor.
    #[allow(unsafe_code)]
    let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: this is the descriptor returned by the successful memfd_create above.
    #[allow(unsafe_code)]
    let mut file = unsafe { File::from_raw_fd(fd) };
    for part in parts {
        file.write_all(part)?;
    }
    // SAFETY: this command acts only on this owned descriptor and takes an integer mask.
    #[allow(unsafe_code)]
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, SEALS) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file.into())
}

/// Read an immutable payload up to the supplied byte ceiling.
pub fn read(fd: OwnedFd, max_len: u64) -> io::Result<Vec<u8>> {
    let (mut file, len) = checked_file(fd, max_len)?;
    file.rewind()?;
    let mut data = Vec::with_capacity(len);
    file.read_to_end(&mut data)?;
    Ok(data)
}

fn checked_file(fd: OwnedFd, max_len: u64) -> io::Result<(File, usize)> {
    // SAFETY: the descriptor is live and F_GET_SEALS takes no variadic argument.
    #[allow(unsafe_code)]
    let seals = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
    if seals < 0 || seals & SEALS != SEALS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bulk payload descriptor is not sealed"));
    }
    let file = File::from(fd);
    let len = file.metadata()?.len();
    if len > max_len || len > isize::MAX as u64 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bulk payload exceeds its byte limit"));
    }
    Ok((file, len as usize))
}

/// An immutable payload whose mapping lives until the last consumer drops it.
pub struct MappedPayload {
    start: NonNull<u8>,
    len: usize,
}

// SAFETY: the mapping is read-only and the sealed file cannot be resized or written.
#[allow(unsafe_code)]
unsafe impl Send for MappedPayload {}

// SAFETY: all references expose only immutable bytes backed by the sealed file.
#[allow(unsafe_code)]
unsafe impl Sync for MappedPayload {}

impl AsRef<[u8]> for MappedPayload {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: this mapping owns the readable range for its lifetime (or is empty).
        #[allow(unsafe_code)]
        unsafe {
            std::slice::from_raw_parts(self.start.as_ptr(), self.len)
        }
    }
}

impl Drop for MappedPayload {
    fn drop(&mut self) {
        if self.len > 0 {
            // SAFETY: this object exclusively owns the mapping at this address and length.
            #[allow(unsafe_code)]
            unsafe {
                libc::munmap(self.start.as_ptr().cast(), self.len);
            }
        }
    }
}

/// Map an immutable payload for zero-copy transfer into an HTTP response.
pub fn map(fd: OwnedFd, max_len: u64) -> io::Result<MappedPayload> {
    let (file, len) = checked_file(fd, max_len)?;
    if len == 0 {
        return Ok(MappedPayload { start: NonNull::dangling(), len });
    }
    // SAFETY: this file has immutable contents and size, with a checked mapped length.
    #[allow(unsafe_code)]
    let address = unsafe {
        libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0)
    };
    if address == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    let Some(start) = NonNull::new(address.cast()) else {
        // SAFETY: mmap succeeded but its address cannot be represented as a nonnull Rust slice.
        #[allow(unsafe_code)]
        unsafe {
            libc::munmap(address, len);
        }
        return Err(io::Error::other("mmap returned address zero"));
    };
    Ok(MappedPayload { start, len })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_reply_mapping_preserves_sealed_attachments_and_limits() {
        let payload = seal_parts(c"camera-test", [&b"png"[..], &b"depth"[..]]).unwrap();
        let mut writer = File::from(payload.try_clone().unwrap());
        assert_eq!(writer.write_all(b"changed").unwrap_err().raw_os_error(), Some(libc::EPERM));
        assert_eq!(writer.set_len(0).unwrap_err().raw_os_error(), Some(libc::EPERM));
        assert_eq!(map(payload, 8).unwrap().as_ref(), b"pngdepth");
        assert!(map(seal(c"camera-test", b"1234").unwrap(), 3).is_err());
        assert!(map(seal(c"camera-test", b"").unwrap(), 0).unwrap().as_ref().is_empty());
        assert!(map(File::open("/dev/null").unwrap().into(), 8).is_err());
    }
}
