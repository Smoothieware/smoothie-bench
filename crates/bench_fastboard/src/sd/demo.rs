//! The read-only `/demo` volume (documentation/demo-gcode.md), as the bench firmware host serves it
//! (`firmware/host/storage/v2_sd_volume.cpp`): a resolved volume path `demo` or `demo/...` names a file in the
//! bench's shared demo cache. Before a demo path is used, the board asks the bench to make it exist: the path
//! relative to the demo root goes out as one datagram and a 4-byte little-endian errno comes back (0 = done).
//! Writing anything under `demo` fails (`EROFS`). Without the bench's sockets `/demo` names nothing.
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The demo cache folder and the request socket to the bench's demo service.
#[derive(Debug, Clone)]
pub struct Demo {
    socket: Arc<UnixDatagram>,
    root: PathBuf,
}

impl Demo {
    /// The volume from the bench's descriptors: `socket` (`--bench-demo-fd`), `root` (`--bench-demo-root`, a
    /// read-only directory descriptor). `None` when either is unusable.
    pub fn from_descriptors(socket: std::os::fd::RawFd, root: std::os::fd::RawFd) -> Option<Self> {
        let root = std::fs::canonicalize(format!("/proc/self/fd/{root}")).ok().filter(|p| p.is_dir())?;
        // SAFETY: the bench passed this descriptor to this process for the demo socket and nothing else owns it.
        #[allow(unsafe_code)]
        let socket = unsafe { <UnixDatagram as std::os::fd::FromRawFd>::from_raw_fd(socket) };
        Some(Self { socket: Arc::new(socket), root })
    }

    /// A volume over an already connected socket and a cache folder (tests).
    #[cfg(test)]
    pub fn new(socket: UnixDatagram, root: PathBuf) -> Self {
        Self { socket: Arc::new(socket), root }
    }

    /// Asks the bench to make `relative` (empty for the root) exist; the errno, 0 when it does.
    fn ensure(&self, relative: &str) -> i32 {
        let mut stale = [0u8; 4];
        // Drop late answers of an earlier timed-out request, like the firmware.
        let _ = self.socket.set_nonblocking(true);
        while self.socket.recv(&mut stale).is_ok() {}
        let _ = self.socket.set_nonblocking(false);
        if self.socket.send(relative.as_bytes()).is_err() {
            return libc::EIO;
        }
        let mut code = [0u8; 4];
        match self.socket.recv(&mut code) {
            Ok(4) => i32::try_from(u32::from_le_bytes(code)).unwrap_or(libc::EIO),
            _ => libc::EIO,
        }
    }

    /// Host path of the resolved volume path `rel` (`demo` or `demo/...`) once the bench made it exist.
    pub(super) fn host(&self, rel: &str) -> Option<PathBuf> {
        let relative = if rel == "demo" { "" } else { rel.strip_prefix("demo/")? };
        (self.ensure(relative) == 0).then(|| {
            if relative.is_empty() {
                self.root.clone()
            } else {
                self.root.join(relative)
            }
        })
    }

    /// The cache folder.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// Whether the resolved volume path `rel` is on the demo volume.
pub(crate) fn is_demo(rel: &str) -> bool {
    rel == "demo" || rel.starts_with("demo/")
}
