//! Bench end of a board's record channel (SOCK_SEQPACKET): reads firmware records, waits for HELLO,
//! answers PACE with grants (plan 13 AB-14).
use bench_wire::body::{HelloBody, PaceReport};
use bench_wire::request::{hello_request, pace_grant};
use bench_wire::{parse_records, record_kind, Record};
use std::os::fd::RawFd;

/// Both ends of a new record channel: `(bench_end, firmware_end)`. The firmware end keeps its number across exec.
///
/// # Errors
/// Returns a message when the socket pair cannot be created.
pub fn open_pair() -> Result<(RawFd, RawFd), String> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array for two descriptors.
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) } != 0 {
        return Err(format!("record socketpair: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: fds[0] is ours; the bench end must not leak into the child.
    unsafe {
        libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
        let flags = libc::fcntl(fds[1], libc::F_GETFL);
        libc::fcntl(fds[1], libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Ok((fds[0], fds[1]))
}

/// What the bench has seen so far on one channel.
#[derive(Debug, Default, Clone)]
pub struct Observed {
    /// Last HELLO.
    pub hello: Option<HelloBody>,
    /// HELLO records seen.
    pub hello_count: u32,
    /// Last PACE report.
    pub pace: Option<PaceReport>,
    /// Records seen per kind (index = kind, 0..32).
    pub kinds: [u32; 32],
    /// Largest record time seen (simulated microseconds).
    pub max_time_us: u64,
}

/// Reader/answerer for one board.
pub struct RecordChannel {
    fd: RawFd,
    /// Everything seen.
    pub seen: Observed,
    /// When set, every record received is also appended to [`Self::log`].
    pub keep: bool,
    /// Records kept while [`Self::keep`] was set.
    pub log: Vec<Record>,
    granted_us: u64,
    /// Receive buffer kept between polls (taken while a poll runs).
    buf: Vec<u8>,
}

impl Drop for RecordChannel {
    fn drop(&mut self) {
        // SAFETY: the descriptor is owned by this value.
        unsafe { libc::close(self.fd) };
    }
}

impl RecordChannel {
    /// Takes ownership of the bench end.
    #[must_use]
    pub fn new(fd: RawFd) -> Self {
        Self { fd, seen: Observed::default(), keep: false, log: Vec::new(), granted_us: 0, buf: Vec::new() }
    }

    /// Moves to the socket of `replacement` for a restarted firmware, keeping what was seen; the old end closes.
    pub(crate) fn reconnect(&mut self, mut replacement: Self) {
        std::mem::swap(&mut self.fd, &mut replacement.fd);
        self.seen.hello_count = 0;
    }

    /// The bench-end descriptor (still owned by this value).
    #[must_use]
    pub fn raw_fd(&self) -> RawFd {
        self.fd
    }

    fn send(&self, batch: &[u8]) {
        // SAFETY: valid buffer; a full socket just drops this best-effort message.
        unsafe { libc::send(self.fd, batch.as_ptr().cast(), batch.len(), libc::MSG_DONTWAIT) };
    }

    /// Asks the firmware to announce itself.
    pub fn request_hello(&self) {
        let mut batch = Vec::new();
        hello_request(&mut batch, 0);
        self.send(&batch);
    }

    /// Forces or releases a declared input pin (bench to firmware).
    pub fn override_input(&self, pin: u8, level: bench_wire::request::InputLevel, now_us: u64) {
        let mut batch = Vec::new();
        bench_wire::request::input_override(&mut batch, pin, level, now_us);
        self.send(&batch);
    }

    /// Grants simulated time up to `limit_us` (never lowers a grant).
    pub fn grant(&mut self, limit_us: u64) {
        if limit_us > self.granted_us {
            self.granted_us = limit_us;
            let mut batch = Vec::new();
            pace_grant(&mut batch, limit_us);
            self.send(&batch);
        }
    }

    /// Waits up to `timeout_ms` for data, then drains and returns the records; HELLO and PACE update [`Self::seen`].
    pub fn poll(&mut self, timeout_ms: i32) -> Vec<Record> {
        let mut out = Vec::new();
        let mut pfd = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        if unsafe { libc::poll(&mut pfd, 1, timeout_ms) } <= 0 {
            return out;
        }
        let mut buf = std::mem::take(&mut self.buf);
        if buf.is_empty() {
            buf = vec![0u8; 65536];
        }
        loop {
            // SAFETY: buffer is valid for its length.
            let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
            if n <= 0 {
                break;
            }
            let Some(records) = parse_records(&buf[..n as usize]) else { continue };
            for record in records {
                self.seen.max_time_us = self.seen.max_time_us.max(record.time_us);
                if let Some(slot) = self.seen.kinds.get_mut(usize::from(record.kind)) {
                    *slot += 1;
                }
                match record.kind {
                    record_kind::HELLO => {
                        self.seen.hello = HelloBody::parse(&record.payload);
                        self.seen.hello_count += 1;
                    }
                    record_kind::PACE => self.seen.pace = PaceReport::parse(&record.payload),
                    _ => {}
                }
                if self.keep {
                    self.log.push(record.clone());
                }
                out.push(record);
            }
        }
        self.buf = buf;
        out
    }
}
