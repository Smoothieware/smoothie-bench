//! Poll the control socket and a coalesced readiness notification from the ingest queue.
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

pub(crate) struct IngestWakeup(OwnedFd);

impl IngestWakeup {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: eventfd returns a new descriptor on success.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the successful call returned an owned descriptor.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub(crate) fn signal(&self) {
        let increment = 1u64;
        loop {
            // SAFETY: this eventfd accepts an eight-byte native-endian integer.
            let result = unsafe { libc::write(self.0.as_raw_fd(), (&raw const increment).cast(), 8) };
            if result >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                // A full counter is already readable. The timed poll still bounds any other failure.
                return;
            }
        }
    }

    pub(crate) fn wait(&self, control: RawFd, timeout_ms: i32) {
        let mut sources = [
            libc::pollfd { fd: control, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: the two pollfds are initialized and live for the duration of poll.
        let ready = unsafe { libc::poll(sources.as_mut_ptr(), 2, timeout_ms) };
        if ready > 0 && sources[1].revents & libc::POLLIN != 0 {
            let mut count = 0u64;
            // SAFETY: this descriptor transfers an eight-byte event count.
            unsafe { libc::read(self.0.as_raw_fd(), (&raw mut count).cast(), 8) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn ingest_notifications_coalesce_without_consuming_control_messages() {
        let wakeup = IngestWakeup::new().unwrap();
        let (control, peer) = UnixDatagram::pair().unwrap();
        control.set_nonblocking(true).unwrap();
        peer.send(b"command").unwrap();
        wakeup.signal();
        wakeup.signal();
        wakeup.wait(control.as_raw_fd(), 0);

        let mut count = 0u64;
        let result = unsafe { libc::read(wakeup.0.as_raw_fd(), (&raw mut count).cast(), 8) };
        assert_eq!(result, -1);
        assert_eq!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock);
        let mut command = [0; 7];
        assert_eq!(control.recv(&mut command).unwrap(), command.len());
        assert_eq!(&command, b"command");
    }
}
