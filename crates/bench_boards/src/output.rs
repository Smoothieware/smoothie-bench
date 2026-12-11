//! Firmware console capture: one pseudo-terminal per board, a 200-line ring of the newest lines and the warnings the lines map to
//! (plan 13 AB-09 and AB-11, spec 13.8).
use crate::diagnostics::warning_for_line;
use bench_types::warning::Warning;
use std::collections::VecDeque;
use std::os::fd::RawFd;

/// Lines kept per board.
pub const RING_LINES: usize = 200;

/// Longest line kept whole; longer ones are cut.
const MAX_LINE: usize = 4096;

/// One captured line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    /// Position in this process's output, from 1.
    pub seq: u64,
    /// When the line was complete.
    pub at: std::time::SystemTime,
    /// Text (invalid UTF-8 replaced).
    pub text: String,
    /// The line was longer than 4 KiB and was cut.
    pub is_truncated: bool,
}

/// Terminal for one firmware process: the bench reads the master, the child's stdout and stderr write the slave.
pub struct Output {
    read_fd: RawFd,
    write_fd: RawFd,
    partial: Vec<u8>,
    lines: VecDeque<LogLine>,
    seq: u64,
    cut: bool,
    warnings: Vec<Warning>,
    board: String,
}

impl Output {
    /// Opens the terminal (master read end nonblocking) for board `board`.
    ///
    /// # Errors
    /// Returns a message when the terminal cannot be opened.
    pub fn new(board: &str) -> Result<Self, String> {
        let mut fds = [0 as RawFd; 2];
        // A pseudo-terminal, not a pipe: the firmware's stdio then line-buffers its output instead of holding 4 KiB.
        // SAFETY: valid output array; the optional name, termios and window arguments are null.
        let rc = unsafe {
            libc::openpty(&mut fds[0], &mut fds[1], std::ptr::null_mut(), std::ptr::null(), std::ptr::null())
        };
        if rc != 0 {
            return Err(format!("openpty: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: both descriptors are valid; the master is read without blocking, neither end is inherited by exec.
        unsafe {
            let flags = libc::fcntl(fds[0], libc::F_GETFL);
            libc::fcntl(fds[0], libc::F_SETFL, flags | libc::O_NONBLOCK);
            libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(fds[1], libc::F_SETFD, libc::FD_CLOEXEC);
            let mut mode: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fds[1], &mut mode) == 0 {
                libc::cfmakeraw(&mut mode);
                libc::tcsetattr(fds[1], libc::TCSANOW, &mode);
            }
        }
        Ok(Self {
            read_fd: fds[0],
            write_fd: fds[1],
            partial: Vec::new(),
            lines: VecDeque::new(),
            seq: 0,
            cut: false,
            warnings: Vec::new(),
            board: board.to_owned(),
        })
    }

    /// The slave descriptor to give to the child (still owned by this value).
    #[must_use]
    pub fn write_fd(&self) -> RawFd {
        self.write_fd
    }

    /// Reads everything available, splits lines, keeps the ring and maps lines to warnings.
    pub fn drain(&mut self) {
        let mut buf = [0u8; 8192];
        loop {
            // SAFETY: the buffer is valid for its length.
            let n = unsafe { libc::read(self.read_fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            for &byte in &buf[..n as usize] {
                if byte == b'\n' {
                    let line = String::from_utf8_lossy(&self.partial).trim_end_matches('\r').to_owned();
                    self.partial.clear();
                    self.push_line(line);
                } else if self.partial.len() < MAX_LINE {
                    self.partial.push(byte);
                } else {
                    self.cut = true;
                }
            }
        }
    }

    fn push_line(&mut self, line: String) {
        if let Some(warning) = warning_for_line(&self.board, &line) {
            if !self.warnings.iter().any(|w| w.code == warning.code && w.message == warning.message) {
                self.warnings.push(warning);
            }
        }
        if self.lines.len() == RING_LINES {
            self.lines.pop_front();
        }
        self.seq += 1;
        let is_truncated = std::mem::take(&mut self.cut);
        self.lines.push_back(LogLine {
            seq: self.seq,
            at: std::time::SystemTime::now(),
            text: line,
            is_truncated,
        });
    }

    /// The newest lines, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.lines.iter().map(|line| line.text.clone()).collect()
    }

    /// The kept lines after `seq`, oldest first.
    #[must_use]
    pub fn entries_after(&self, seq: u64) -> Vec<LogLine> {
        self.lines.iter().filter(|line| line.seq > seq).cloned().collect()
    }

    /// Distinct warnings produced so far.
    #[must_use]
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: both descriptors are owned by this value.
        unsafe {
            libc::close(self.read_fd);
            libc::close(self.write_fd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_ring_and_warnings() {
        let mut out = Output::new("board0").unwrap();
        let text = "ERROR: Configure failed\nplain line\nWARNING: ADC3 board voltage and MCU temperature are unsupported in the host simulator\npartial";
        // SAFETY: writes a valid buffer to the owned write end.
        unsafe { libc::write(out.write_fd(), text.as_ptr().cast(), text.len()) };
        out.drain();
        assert_eq!(out.lines().len(), 3);
        let codes: Vec<&str> = out.warnings().iter().map(|w| w.code.as_str()).collect();
        assert_eq!(codes, ["board.firmware_error", "board.unsupported_adc3"]);
        for i in 0..300 {
            let line = format!("line {i}\n");
            // SAFETY: as above.
            unsafe { libc::write(out.write_fd(), line.as_ptr().cast(), line.len()) };
        }
        out.drain();
        assert_eq!(out.lines().len(), RING_LINES);
        assert_eq!(out.lines().last().unwrap(), "line 299");
    }
}
