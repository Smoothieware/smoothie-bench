//! Return path to one firmware (spec 02 section 2.9.5): ordered input overrides, the latest pace grant and a
//! `Hello` request, sent in packets of at most 4096 bytes (16 per flush), retried when the socket is full.
use bench_types::PinIndex;
use bench_wire::event::{EventPosition, InputPosition};
use bench_wire::request::{
    hello_request, input_drain, input_override, observed_input_pace_grant, probe_ready, InputLevel,
};
use std::collections::{BTreeMap, VecDeque};
use std::os::fd::RawFd;

const PACKET_MAX: usize = crate::contract::FIRMWARE_CONTROL_PACKET_MAX;
const PACKETS_PER_FLUSH: usize = crate::contract::FIRMWARE_CONTROL_PACKETS_PER_POLL;

/// Result of a flush.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlushResult {
    /// Packets sent.
    pub packets: usize,
    /// True when something is still waiting (the socket was full).
    pub pending: bool,
}

/// Outcome of draining a board generation's final input commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseDrain {
    /// Firmware acknowledged applying every pending input command, including the releases.
    Applied,
    /// The board generation no longer owns an open return channel.
    Closed,
    /// Firmware application could not be confirmed within the caller's deadline.
    TimedOut,
}

struct InputDrain {
    token: u64,
    release_count: u16,
    sent: bool,
    applied: bool,
}

#[derive(Clone, Copy)]
struct PendingInput {
    pin: u8,
    level: InputLevel,
    at_us: u64,
    source: Option<EventPosition>,
    held: Option<EventPosition>,
}

/// Collects commands and writes them to `fd`; the descriptor stays owned by the caller.
pub struct ReturnWriter {
    fd: RawFd,
    generation_started: bool,
    inputs: VecDeque<PendingInput>,
    active: BTreeMap<u8, InputLevel>,
    encoder: Option<(u8, u32, u32)>,
    grant: Option<u64>,
    sent_grant: u64,
    hello: bool,
    probe_ready: Option<(PinIndex, u32)>,
    input_drain: Option<InputDrain>,
    /// The firmware end of the channel is gone.
    peer_gone: bool,
}

impl ReturnWriter {
    /// A writer for the bench end `fd` of a record channel.
    #[must_use]
    pub fn new(fd: RawFd) -> Self {
        Self {
            fd,
            generation_started: true,
            inputs: VecDeque::new(),
            active: BTreeMap::new(),
            encoder: None,
            grant: None,
            sent_grant: 0,
            hello: false,
            probe_ready: None,
            input_drain: None,
            peer_gone: false,
        }
    }

    /// Enqueues a change forcing `pin` to `level`.
    pub fn set_input(&mut self, pin: PinIndex, level: bool) {
        self.set_input_at(pin, level, 0);
    }

    /// Forces `pin` to `level`, preserving the model's effective simulated time for recording.
    pub fn set_input_at(&mut self, pin: PinIndex, level: bool, at_us: u64) {
        self.set_positioned_input(pin, level, at_us, None);
    }

    /// Forces a pin and retains the source event for recording, including during send retries.
    pub fn set_positioned_input(
        &mut self,
        pin: PinIndex,
        level: bool,
        at_us: u64,
        source_event: Option<EventPosition>,
    ) {
        self.set_held_input(pin, level, at_us, source_event, None);
    }

    /// Forces a pin and retains both its source and the held report authorizing delivery.
    pub fn set_held_input(
        &mut self,
        pin: PinIndex,
        level: bool,
        at_us: u64,
        source: Option<EventPosition>,
        held: Option<EventPosition>,
    ) {
        if self.input_drain.is_some() {
            return;
        }
        let level = if level { InputLevel::High } else { InputLevel::Low };
        if self.fd >= 0 {
            self.inputs.push_back(PendingInput { pin: pin.0, level, at_us, source, held });
        }
        self.active.insert(pin.0, level);
    }

    /// Releases `pin`.
    pub fn release_input(&mut self, pin: PinIndex) {
        self.release_positioned_input(pin, 0, None);
    }

    /// Releases the pin and retains the command's time and source event in recordings.
    pub fn release_positioned_input(
        &mut self,
        pin: PinIndex,
        at_us: u64,
        source_event: Option<EventPosition>,
    ) {
        if self.input_drain.is_some() {
            return;
        }
        if self.fd >= 0 {
            self.inputs.push_back(PendingInput {
                pin: pin.0,
                level: InputLevel::Release,
                at_us,
                source: source_event,
                held: None,
            });
        }
        self.active.remove(&pin.0);
    }

    /// Attach the spindle sample to the next pace grant, including retries.
    pub fn encoder(&mut self, pin: u8, count: u32, turn: u32) {
        self.encoder = Some((pin, count, turn));
    }

    /// Raises the pace ceiling (a lower value is ignored: ceilings are monotonic per generation).
    pub fn grant(&mut self, limit_us: u64) {
        if self.input_drain.is_none() && limit_us > self.grant.unwrap_or(self.sent_grant) {
            self.grant = Some(limit_us);
        }
    }

    /// Lets the armed firmware command begin after preceding input overrides are applied.
    pub fn probe_ready(&mut self, pin: PinIndex, token: u32) {
        if self.input_drain.is_none() {
            self.probe_ready = Some((pin, token));
        }
    }

    /// Asks the firmware to announce itself again.
    pub fn request_hello(&mut self) {
        if self.input_drain.is_none() {
            self.hello = true;
        }
    }

    /// Re-asserts active overrides before the first grant and returns the preceding descriptor.
    pub fn new_generation(&mut self, fd: RawFd) -> RawFd {
        let previous = std::mem::replace(&mut self.fd, fd);
        self.peer_gone = false;
        self.encoder = None;
        self.grant = None;
        self.sent_grant = 0;
        self.inputs = self
            .active
            .iter()
            .map(|(&pin, &level)| PendingInput { pin, level, at_us: 0, source: None, held: None })
            .collect();
        self.hello = false;
        self.probe_ready = None;
        self.input_drain = None;
        previous
    }

    /// Active overrides (pin, level) for checkpoints.
    #[must_use]
    pub fn active_overrides(&self) -> Vec<(PinIndex, bool)> {
        self.active.iter().map(|(p, l)| (PinIndex(*p), matches!(l, InputLevel::High))).collect()
    }

    pub(crate) fn queue_final_releases(&mut self, at_us: u64, token: u64) {
        if self.input_drain.is_some() {
            return;
        }
        self.grant = None;
        self.probe_ready = None;
        self.hello = false;
        let release_count = self.active.len() as u16;
        for (pin, _) in self.active_overrides() {
            self.release_positioned_input(pin, at_us, None);
        }
        self.input_drain = Some(InputDrain { token, release_count, sent: false, applied: false });
    }

    pub(crate) fn record_input_drain(&mut self, token: u64) {
        if let Some(drain) = &mut self.input_drain {
            if drain.sent && drain.token == token {
                drain.applied = true;
            }
        }
    }

    pub(crate) fn drain_status(&self) -> Option<ReleaseDrain> {
        if self.input_drain.as_ref().is_some_and(|drain| drain.applied) {
            Some(ReleaseDrain::Applied)
        } else if self.fd < 0 {
            Some(ReleaseDrain::Closed)
        } else {
            None
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.generation_started && self.has_queued_commands()
    }

    pub(crate) fn set_generation_started(&mut self, started: bool) {
        self.generation_started = started;
    }

    fn has_queued_commands(&self) -> bool {
        self.fd >= 0
            && (!self.inputs.is_empty()
                || self.grant.is_some()
                || self.hello
                || self.probe_ready.is_some()
                || self.input_drain.as_ref().is_some_and(|drain| !drain.sent))
    }

    pub(crate) fn disconnect(&mut self) -> RawFd {
        self.inputs.clear();
        self.grant = None;
        self.probe_ready = None;
        self.hello = false;
        std::mem::replace(&mut self.fd, -1)
    }

    /// Whether nothing written here can reach the firmware any more.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.peer_gone || self.fd < 0
    }

    fn send(&mut self, batch: &[u8]) -> bool {
        // SAFETY: valid buffer; a full socket returns EAGAIN and the data stays queued here.
        let n = unsafe {
            libc::send(self.fd, batch.as_ptr().cast(), batch.len(), libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
        };
        if n < 0 {
            use std::io::ErrorKind::{BrokenPipe, ConnectionRefused, ConnectionReset, NotConnected};
            let kind = std::io::Error::last_os_error().kind();
            self.peer_gone |= matches!(kind, BrokenPipe | ConnectionRefused | ConnectionReset | NotConnected);
        }
        n >= 0
    }

    /// Sends what is waiting: `Hello` request, then the inputs, then one `Pace`; stops at the first full socket and
    /// keeps what was not sent.
    pub fn flush(&mut self) -> FlushResult {
        self.flush_with(|_, _| {})
    }

    /// Reports only complete packets successfully sent to firmware, in their send order.
    pub(crate) fn flush_with(&mut self, mut sent_packet: impl FnMut(&[u8], &[InputPosition])) -> FlushResult {
        if !self.generation_started {
            return FlushResult { packets: 0, pending: self.has_queued_commands() };
        }
        #[derive(Default)]
        struct Packet {
            bytes: Vec<u8>,
            positions: Vec<InputPosition>,
            hello: bool,
            grant: Option<u64>,
            probe_ready: bool,
            input_drain: bool,
        }
        let mut packets: Vec<Packet> = Vec::new();
        let mut current = Packet::default();
        if self.hello {
            hello_request(&mut current.bytes, 0);
            current.hello = true;
        }
        for &PendingInput { pin, level, at_us, source, held } in &self.inputs {
            if current.bytes.len() + 17 > PACKET_MAX {
                packets.push(std::mem::take(&mut current));
                if packets.len() == PACKETS_PER_FLUSH {
                    break;
                }
            }
            input_override(&mut current.bytes, pin, level, at_us);
            current.positions.push(
                held.map_or(InputPosition::Source(pin, source), |event| {
                    InputPosition::Held(pin, source, event)
                }),
            );
        }
        let drain = self.input_drain.as_ref().filter(|drain| !drain.sent);
        let control_size = 20 * usize::from(self.probe_ready.is_some())
            + 24 * usize::from(self.grant.is_some())
            + 24 * usize::from(self.encoder.is_some() && self.grant.is_some())
            + 26 * usize::from(drain.is_some());
        let contains_all_inputs = packets.len() < PACKETS_PER_FLUSH;
        if control_size > 0 && contains_all_inputs {
            if current.bytes.len() + control_size > PACKET_MAX {
                packets.push(std::mem::take(&mut current));
            }
            if let Some((pin, token)) = self.probe_ready {
                probe_ready(&mut current.bytes, pin.0, token);
                current.probe_ready = true;
            }
            if let Some(limit) = self.grant {
                if let Some((pin, count, turn)) = self.encoder {
                    bench_wire::request::spindle_encoder(&mut current.bytes, pin, count, turn, self.sent_grant);
                }
                observed_input_pace_grant(&mut current.bytes, limit);
                current.grant = Some(limit);
            }
            if let Some(drain) = drain {
                input_drain(&mut current.bytes, drain.token, drain.release_count);
                current.input_drain = true;
            }
        }
        if !current.bytes.is_empty() {
            packets.push(current);
        }
        let total = packets.len();
        let mut sent = 0;
        for packet in packets.into_iter().take(PACKETS_PER_FLUSH) {
            if !self.send(&packet.bytes) {
                break;
            }
            sent_packet(&packet.bytes, &packet.positions);
            sent += 1;
            self.inputs.drain(..packet.positions.len());
            if packet.hello {
                self.hello = false;
            }
            if packet.probe_ready {
                self.probe_ready = None;
            }
            if let Some(drain) = self.input_drain.as_mut().filter(|_| packet.input_drain) {
                drain.sent = true;
            }
            if let Some(limit) = packet.grant {
                self.grant = None;
                self.encoder = None;
                self.sent_grant = limit;
            }
        }
        FlushResult { packets: sent, pending: sent < total || !contains_all_inputs }
    }
}

#[cfg(test)]
mod tests {
    use super::ReturnWriter;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn a_vanished_firmware_end_marks_the_writer_closed() {
        let (bench, firmware) = UnixDatagram::pair().expect("socket pair");
        let mut writer = ReturnWriter::new(bench.as_raw_fd());
        writer.set_generation_started(true);
        drop(firmware);
        writer.request_hello();
        writer.flush();
        assert!(writer.is_closed());
    }
}
