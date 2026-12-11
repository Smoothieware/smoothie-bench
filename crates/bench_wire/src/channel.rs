//! Control channel: a `SOCK_SEQPACKET` socket carrying `SBIP` packets with optional descriptors (`SCM_RIGHTS`, at
//! most [`MAX_DESCRIPTORS`] per message). Received descriptors are marked close-on-exec at once.
#![allow(unsafe_code)]
use crate::ipc::{decode, encode, Header, IpcError, Message, MAX_MESSAGE_BYTES};
use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicU64, Ordering};

/// Descriptors one message may carry.
pub const MAX_DESCRIPTORS: usize = 8;

/// What one receive produced.
#[derive(Debug)]
pub enum Received<M> {
    /// A message with the descriptors that came with it (owned by the caller).
    Message {
        /// Envelope fields.
        header: Header,
        /// Decoded body.
        message: M,
        /// Attached descriptors.
        fds: Vec<RawFd>,
    },
    /// Nothing arrived within the timeout.
    Timeout,
    /// The peer closed the channel.
    Closed,
    /// A packet arrived that is not a valid message of this direction (a protocol error: close the channel).
    Invalid(IpcError),
}

/// One end of a control socketpair; closes its descriptor on drop.
pub struct ControlChannel {
    fd: RawFd,
    seq: AtomicU64,
}

impl Drop for ControlChannel {
    fn drop(&mut self) {
        // SAFETY: the descriptor is owned by this value.
        unsafe { libc::close(self.fd) };
    }
}

/// A receive outcome that automatically closes unused descriptors.
pub enum OwnedReceived<M> {
    /// A valid packet and its descriptors.
    Message {
        /// Wire header.
        header: Header,
        /// Decoded message.
        message: M,
        /// Descriptors in transfer order.
        fds: Vec<std::os::fd::OwnedFd>,
    },
    /// No message arrived before the deadline.
    Timeout,
    /// The peer disconnected.
    Closed,
    /// The received message could not be decoded.
    Invalid(IpcError),
}

impl ControlChannel {
    /// Creates a connected pair (both close-on-exec).
    ///
    /// # Errors
    /// Returns the OS error.
    pub fn pair() -> io::Result<(Self, Self)> {
        let mut fds = [0 as RawFd; 2];
        // SAFETY: valid output array.
        let rc = unsafe {
            libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0, fds.as_mut_ptr())
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((Self::from_raw(fds[0]), Self::from_raw(fds[1])))
    }

    /// Takes ownership of an inherited descriptor (the `--control-fd=N` of a child).
    #[must_use]
    pub fn from_raw(fd: RawFd) -> Self {
        Self { fd, seq: AtomicU64::new(1) }
    }

    /// The descriptor number (still owned by this value).
    #[must_use]
    pub fn raw_fd(&self) -> RawFd {
        self.fd
    }

    /// Sends `message` with `fds` attached.
    ///
    /// # Errors
    /// Returns an error when the message is too large, too many descriptors are given or the send fails.
    pub fn send<M: Message>(&self, request_id: u64, message: &M, fds: &[RawFd]) -> io::Result<()> {
        if fds.len() > MAX_DESCRIPTORS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many descriptors"));
        }
        let packet = encode(self.seq.fetch_add(1, Ordering::Relaxed), request_id, message)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        send_packet(self.fd, &packet, fds, libc::MSG_NOSIGNAL)
    }

    /// Sends `message` without blocking and without descriptors; `Ok(false)` when the socket buffer is full and
    /// the message was not sent (latest-wins publishers drop it and send the next one).
    ///
    /// # Errors
    /// Returns an error when the message is too large or the peer is gone.
    pub fn try_send<M: Message>(&self, request_id: u64, message: &M) -> io::Result<bool> {
        self.try_send_with_fds(request_id, message, &[])
    }

    /// Attempts to send a message and descriptors without blocking.
    pub fn try_send_with_fds<M: Message>(
        &self,
        request_id: u64,
        message: &M,
        fds: &[RawFd],
    ) -> io::Result<bool> {
        if fds.len() > MAX_DESCRIPTORS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many descriptors"));
        }
        let packet = encode(self.seq.fetch_add(1, Ordering::Relaxed), request_id, message)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        match send_packet(self.fd, &packet, fds, libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Waits up to `timeout_ms` (-1 forever) for one message.
    pub fn recv<M: Message>(&self, timeout_ms: i32) -> Received<M> {
        let mut pfd = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        let ready = unsafe { libc::poll(&raw mut pfd, 1, timeout_ms) };
        if ready == 0 {
            return Received::Timeout;
        }
        if ready < 0 {
            return if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                Received::Timeout
            } else {
                Received::Closed
            };
        }
        match recv_packet(self.fd) {
            Ok(Some((packet, fds))) => match decode::<M>(&packet) {
                Ok((header, message)) => Received::Message { header, message, fds },
                Err(error) => {
                    for fd in fds {
                        // SAFETY: descriptors just received and owned here.
                        unsafe { libc::close(fd) };
                    }
                    Received::Invalid(error)
                }
            },
            Ok(None) | Err(_) => Received::Closed,
        }
    }

    /// Receives a message with automatic descriptor ownership.
    pub fn recv_owned<M: Message>(&self, timeout_ms: i32) -> OwnedReceived<M> {
        match self.recv(timeout_ms) {
            Received::Message { header, message, fds } => {
                OwnedReceived::Message { header, message, fds: crate::memfd::received_fds(fds) }
            }
            Received::Timeout => OwnedReceived::Timeout,
            Received::Closed => OwnedReceived::Closed,
            Received::Invalid(error) => OwnedReceived::Invalid(error),
        }
    }

    /// Clears close-on-exec so a child inherits this end, and returns the descriptor number.
    pub fn make_inheritable(&self) -> RawFd {
        // SAFETY: valid descriptor.
        unsafe { libc::fcntl(self.fd, libc::F_SETFD, 0) };
        self.fd
    }
}

fn send_packet(fd: RawFd, packet: &[u8], fds: &[RawFd], flags: libc::c_int) -> io::Result<()> {
    let mut iov = libc::iovec { iov_base: packet.as_ptr().cast_mut().cast(), iov_len: packet.len() };
    let space = if fds.is_empty() {
        0
    } else {
        // SAFETY: arithmetic only.
        unsafe { libc::CMSG_SPACE(std::mem::size_of_val(fds) as u32) as usize }
    };
    let mut control = vec![0u8; space];
    // SAFETY: zeroed msghdr is a valid initial value; fields set below.
    let mut header: libc::msghdr = unsafe { std::mem::zeroed() };
    header.msg_iov = &raw mut iov;
    header.msg_iovlen = 1;
    if !fds.is_empty() {
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = space;
        // SAFETY: the control buffer holds exactly one cmsg for `fds`.
        unsafe {
            let cmsg = libc::CMSG_FIRSTHDR(&raw const header);
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of_val(fds) as u32) as usize;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr().cast::<u8>(),
                libc::CMSG_DATA(cmsg),
                std::mem::size_of_val(fds),
            );
        }
    }
    loop {
        // SAFETY: header points at valid buffers for the call.
        let sent = unsafe { libc::sendmsg(fd, &raw const header, flags) };
        if sent >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn recv_packet(fd: RawFd) -> io::Result<Option<(Vec<u8>, Vec<RawFd>)>> {
    let mut buffer = vec![0u8; MAX_MESSAGE_BYTES + 1];
    let mut iov = libc::iovec { iov_base: buffer.as_mut_ptr().cast(), iov_len: buffer.len() };
    // SAFETY: arithmetic only.
    let space = unsafe { libc::CMSG_SPACE((MAX_DESCRIPTORS * std::mem::size_of::<RawFd>()) as u32) as usize };
    let mut control = vec![0u8; space];
    // SAFETY: zeroed msghdr is valid; fields set below.
    let mut header: libc::msghdr = unsafe { std::mem::zeroed() };
    header.msg_iov = &raw mut iov;
    header.msg_iovlen = 1;
    header.msg_control = control.as_mut_ptr().cast();
    header.msg_controllen = space;
    let received = loop {
        // SAFETY: header points at valid buffers; MSG_CMSG_CLOEXEC marks received descriptors close-on-exec.
        let n = unsafe { libc::recvmsg(fd, &raw mut header, libc::MSG_CMSG_CLOEXEC) };
        if n >= 0 {
            break n as usize;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    };
    let mut fds = Vec::new();
    // SAFETY: walks the control messages the kernel wrote into `control`.
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&raw const header);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let bytes = (*cmsg).cmsg_len - libc::CMSG_LEN(0) as usize;
                let count = bytes / std::mem::size_of::<RawFd>();
                let data = libc::CMSG_DATA(cmsg);
                for i in 0..count {
                    let mut raw = [0u8; std::mem::size_of::<RawFd>()];
                    std::ptr::copy_nonoverlapping(data.add(i * raw.len()), raw.as_mut_ptr(), raw.len());
                    fds.push(RawFd::from_ne_bytes(raw));
                }
            }
            cmsg = libc::CMSG_NXTHDR(&raw const header, cmsg);
        }
    }
    if received == 0 && fds.is_empty() {
        return Ok(None);
    }
    buffer.truncate(received);
    Ok(Some((buffer, fds)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{MainToSim, SimToMain};
    use std::io::{Read, Write};
    use std::os::fd::FromRawFd;

    #[test]
    fn passes_a_descriptor_that_still_works() {
        let (main, child) = ControlChannel::pair().unwrap();
        let mut pipe = [0 as RawFd; 2];
        // SAFETY: valid array.
        assert_eq!(unsafe { libc::pipe(pipe.as_mut_ptr()) }, 0);
        main.send(
            0,
            &MainToSim::AttachBoard {
                board_id: "board0".into(),
                board_generation: 1,
                boot_errors: Vec::new(),
            },
            &[pipe[1]],
        )
        .unwrap();
        // SAFETY: closing our copy of the write end; the receiver holds its own.
        unsafe { libc::close(pipe[1]) };
        match child.recv::<MainToSim>(1000) {
            Received::Message { header, message, fds } => {
                assert_eq!(header.seq, 1);
                assert_eq!(
                    message,
                    MainToSim::AttachBoard {
                        board_id: "board0".into(),
                        board_generation: 1,
                        boot_errors: Vec::new()
                    }
                );
                assert_eq!(fds.len(), 1);
                // SAFETY: descriptors are valid and owned by this test.
                let (mut write, mut read) =
                    unsafe { (std::fs::File::from_raw_fd(fds[0]), std::fs::File::from_raw_fd(pipe[0])) };
                write.write_all(b"through the passed descriptor").unwrap();
                drop(write);
                let mut text = String::new();
                read.read_to_string(&mut text).unwrap();
                assert_eq!(text, "through the passed descriptor");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn timeout_closed_and_invalid() {
        let (a, b) = ControlChannel::pair().unwrap();
        assert!(matches!(b.recv::<SimToMain>(20), Received::Timeout));
        send_packet(a.raw_fd(), b"garbage garbage garbage garbage", &[], libc::MSG_NOSIGNAL).unwrap();
        assert!(matches!(b.recv::<SimToMain>(1000), Received::Invalid(IpcError::BadEnvelope)));
        a.send(0, &MainToSim::DetachBoard { board_id: "board0".into() }, &[]).unwrap();
        // A main-to-simulator packet is not a valid simulator-to-main message (kind 3 unknown there).
        assert!(matches!(b.recv::<SimToMain>(1000), Received::Invalid(IpcError::UnknownKind(3))));
        drop(a);
        assert!(matches!(b.recv::<SimToMain>(1000), Received::Closed));
    }
}
