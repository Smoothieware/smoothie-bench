//! `BoardChannelSource` (spec 02 section 2.7): one reader thread per attached board reading its record channel and
//! handing whole packets to a bounded queue.
#![allow(unsafe_code)]
use crate::event::{BoardSlot, Generation, GenerationEndReason};
use std::collections::VecDeque;
use std::os::fd::RawFd;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const READ_BUFFER: usize = 65536;

/// One whole packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPacket {
    /// Board slot.
    pub board: BoardSlot,
    /// Generation.
    pub generation: Generation,
    /// Microseconds since the source started (statistics only).
    pub arrival_wall_us: u64,
    /// Packet bytes.
    pub bytes: Vec<u8>,
    /// The packet was longer than the read buffer and was cut.
    pub truncated: bool,
}

/// What the source reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceResult {
    /// A packet.
    Packet(RawPacket),
    /// A generation began.
    GenerationStarted {
        /// Board slot.
        board: BoardSlot,
        /// Generation.
        generation: Generation,
        /// Files captured at firmware launch.
        context: Option<Box<crate::sbrec::BoardContext>>,
    },
    /// A generation ended.
    GenerationEnded {
        /// Board slot.
        board: BoardSlot,
        /// Generation.
        generation: Generation,
        /// Why.
        reason: GenerationEndReason,
    },
    /// Nothing within the timeout.
    Timeout,
}

struct Reader {
    board: BoardSlot,
    stop: Arc<Mutex<Option<GenerationEndReason>>>,
    handle: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Queued {
    results: VecDeque<SourceResult>,
    packets: usize,
    max_packets: usize,
}

struct Mailbox {
    capacity: usize,
    queue: Mutex<Queued>,
    changed: Condvar,
}

impl Mailbox {
    // Lifecycle markers share FIFO ordering with packets and do not use packet capacity.
    fn lifecycle(&self, result: SourceResult) {
        self.queue.lock().unwrap().results.push_back(result);
        self.changed.notify_all();
    }

    fn packet(&self, packet: RawPacket, stop: &Mutex<Option<GenerationEndReason>>) -> bool {
        let queue = self.queue.lock().unwrap();
        let mut queue = self
            .changed
            .wait_while(queue, |queue| queue.packets == self.capacity && stop.lock().unwrap().is_none())
            .unwrap();
        if stop.lock().unwrap().is_some() {
            return false;
        }
        queue.results.push_back(SourceResult::Packet(packet));
        queue.packets += 1;
        queue.max_packets = queue.max_packets.max(queue.packets);
        self.changed.notify_all();
        true
    }
}

/// The live source: attach boards, read results.
pub struct BoardChannelSource {
    started: Instant,
    mailbox: Arc<Mailbox>,
    readers: Vec<Reader>,
}

impl BoardChannelSource {
    /// A source whose queue holds `queue` results; a full queue blocks the readers (the firmware's socket then fills).
    #[must_use]
    pub fn new(queue: usize) -> Self {
        let mailbox =
            Mailbox { capacity: queue.max(1), queue: Mutex::new(Queued::default()), changed: Condvar::new() };
        Self { started: Instant::now(), mailbox: Arc::new(mailbox), readers: Vec::new() }
    }

    /// Starts reading `fd` (non-blocking, owned by the source from now on, closed when the reader ends).
    /// A previous channel of the same board is stopped first and yields `GenerationEnded { Reset }`.
    pub fn attach(&mut self, board: BoardSlot, generation: Generation, fd: RawFd) {
        self.attach_with_context(board, generation, fd, None);
    }

    pub(crate) fn attach_with_context(
        &mut self,
        board: BoardSlot,
        generation: Generation,
        fd: RawFd,
        context: Option<Box<crate::sbrec::BoardContext>>,
    ) {
        self.detach(board, GenerationEndReason::Reset);
        // SAFETY: fd is a valid descriptor handed over by the caller.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        let stop = Arc::new(Mutex::new(None));
        let (flag, mailbox, started) = (Arc::clone(&stop), Arc::clone(&self.mailbox), self.started);
        mailbox.lifecycle(SourceResult::GenerationStarted { board, generation, context });
        let handle = std::thread::Builder::new()
            .name(format!("ingest-board{board}"))
            .spawn(move || read_loop(board, generation, fd, &flag, &mailbox, started))
            .ok();
        if handle.is_none() {
            // SAFETY: no reader was started to take custody of this descriptor.
            unsafe { libc::close(fd) };
            self.mailbox.lifecycle(SourceResult::GenerationEnded {
                board,
                generation,
                reason: GenerationEndReason::Stopped,
            });
        }
        self.readers.push(Reader { board, stop, handle });
    }

    /// Stops the reader of `board`.
    pub fn detach(&mut self, board: BoardSlot, reason: GenerationEndReason) {
        if let Some(at) = self.readers.iter().position(|r| r.board == board) {
            let mut reader = self.readers.remove(at);
            {
                // Set the predicate while holding the mailbox lock so a reader cannot miss the wakeup.
                let _queue = self.mailbox.queue.lock().unwrap();
                *reader.stop.lock().unwrap() = Some(reason);
                self.mailbox.changed.notify_all();
            }
            if let Some(h) = reader.handle.take() {
                let _ = h.join();
            }
        }
    }

    /// Next result or `Timeout`.
    pub fn next(&self, timeout: Duration) -> SourceResult {
        let queue = self.mailbox.queue.lock().unwrap();
        let (mut queue, _) = self
            .mailbox
            .changed
            .wait_timeout_while(queue, timeout, |queue| queue.results.is_empty())
            .unwrap();
        let result = queue.results.pop_front().unwrap_or(SourceResult::Timeout);
        if matches!(result, SourceResult::Packet(_)) {
            queue.packets -= 1;
            self.mailbox.changed.notify_all();
        }
        result
    }

    /// Most packets queued at once, excluding lifecycle markers.
    #[must_use]
    pub fn max_packet_depth(&self) -> usize {
        self.mailbox.queue.lock().unwrap().max_packets
    }

    /// Stops every reader; returns when all threads ended.
    pub fn stop(&mut self) {
        let boards: Vec<BoardSlot> = self.readers.iter().map(|r| r.board).collect();
        for b in boards {
            self.detach(b, GenerationEndReason::Stopped);
        }
    }
}

impl Drop for BoardChannelSource {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_loop(
    board: BoardSlot,
    generation: Generation,
    fd: RawFd,
    stop: &Mutex<Option<GenerationEndReason>>,
    mailbox: &Mailbox,
    started: Instant,
) {
    let mut buf = vec![0u8; READ_BUFFER];
    while stop.lock().unwrap().is_none() {
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd; the 50 ms timeout lets the stop flag be seen promptly.
        if unsafe { libc::poll(&raw mut pfd, 1, 50) } <= 0 {
            continue;
        }
        let mut iov = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: buf.len() };
        // SAFETY: zeroed msghdr with one valid iovec.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &raw mut iov;
        msg.msg_iovlen = 1;
        // SAFETY: valid msghdr; MSG_TRUNC reports the full length of a cut packet.
        let n = unsafe { libc::recvmsg(fd, &raw mut msg, libc::MSG_DONTWAIT) };
        if n < 0 {
            let error = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if error == libc::EAGAIN || error == libc::EINTR {
                continue;
            }
            break;
        }
        if n == 0 {
            break;
        }
        let truncated = msg.msg_flags & libc::MSG_TRUNC != 0;
        let packet = RawPacket {
            board,
            generation,
            arrival_wall_us: started.elapsed().as_micros() as u64,
            bytes: buf[..(n as usize).min(READ_BUFFER)].to_vec(),
            truncated,
        };
        if !mailbox.packet(packet, stop) {
            break;
        }
    }
    // SAFETY: the reader owns the descriptor.
    unsafe { libc::close(fd) };
    let reason = stop.lock().unwrap().unwrap_or(GenerationEndReason::Eof);
    mailbox.lifecycle(SourceResult::GenerationEnded { board, generation, reason });
}
