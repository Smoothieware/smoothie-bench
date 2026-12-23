//! The board side of the bench record channel (SOCK_SEQPACKET), with the formats of the firmware adapter
//! (`firmware/host/v2_bench_stream.cpp`): Hello, Declare, State keyframes, Pace reports, Pin, Duty, Temp, Tool,
//! Input acknowledgements, Probe and Homing announcements, plus the fast board's Move records (kind 17).
//!
//! Records are batched and sent in packets of at most [`FLUSH_BYTES`]; a full socket keeps the packet and the
//! caller waits until it is writable (the firmware stops simulated time meanwhile).
use bench_wire::bytes::{get32, get64, put16, put32, put64};
use bench_wire::event::MovePiece;
use bench_wire::record::{parse_records, put_record, record_kind as k, Record, ROUTE_BENCH};
use bench_wire::state::{encode_state, AxisTotals, ChannelState, FullState, PwmState};
use std::io;
use std::rc::Rc;
use tokio::net::UnixDatagram;

/// Packet size the adapter flushes at.
pub const FLUSH_BYTES: usize = 32 * 1024;
/// Ring capacity announced in Hello (the fast board has no ring; the value keeps the bench's bands meaningful).
pub const RING_SIZE: u32 = 1 << 16;
/// Pace control index bits (bench to board).
const PACE_PROBE: u8 = 1;
const PACE_INPUT_OBSERVATIONS: u8 = 2;
const PACE_HOMING: u8 = 4;
const PACE_HOMING_DEBOUNCE: u8 = 8;

/// Handshakes the bench declared it supports in its Pace controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // one flag per independent handshake bit
pub struct BenchSupport {
    /// Probe-ready handshake.
    pub probe_ready: bool,
    /// Homing-ready handshake.
    pub homing_ready: bool,
    /// Homing debounce polls field.
    pub homing_debounce: bool,
    /// 26-byte Input observations.
    pub input_observations: bool,
}

/// A control from the bench.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// Absolute quadrature counter and revolution index.
    Encoder(u32, u32),
    /// New time limit (µs) and supported handshakes.
    Pace {
        /// Simulated time the board may reach.
        limit_us: u64,
        /// Supported handshakes.
        support: BenchSupport,
    },
    /// Force (`Some`) or release (`None`) an input pin; `requested_at` is the control's header time.
    Input {
        /// Pin index.
        pin: u8,
        /// Level.
        level: Option<bool>,
        /// Header time of the control.
        requested_at: u64,
    },
    /// Probe or homing ready acknowledgement (`pin` 255 for homing).
    ProbeReady {
        /// Pin index (or 255).
        pin: u8,
        /// Token.
        token: u32,
    },
    /// Input drain fence to echo.
    InputDrain(Vec<u8>),
    /// Resend Hello.
    Hello,
}

/// Parses the controls of one received packet (malformed packets are ignored, as the adapter does).
pub fn parse_controls(packet: &[u8]) -> Vec<Control> {
    let Some(records) = parse_records(packet) else { return Vec::new() };
    records.iter().filter_map(control_of).collect()
}

fn control_of(record: &Record) -> Option<Control> {
    let p = &record.payload;
    match record.kind {
        k::INPUT if p.len() == 1 && p[0] <= 2 && usize::from(record.index) < crate::pins::PIN_COUNT => {
            Some(Control::Input {
                pin: record.index,
                level: (p[0] < 2).then_some(p[0] == 1),
                requested_at: record.time_us,
            })
        }
        k::PROBE if p.len() == 4 => Some(Control::ProbeReady { pin: record.index, token: get32(p) }),
        k::INPUT_DRAIN if record.index == 0 && p.len() == 10 => Some(Control::InputDrain(p.clone())),
        k::HELLO => Some(Control::Hello),
        k::ENCODER if p.len() == 8 => Some(Control::Encoder(get32(p), get32(&p[4..]))),
        k::PACE if p.len() == 8 => Some(Control::Pace {
            limit_us: get64(p),
            support: BenchSupport {
                probe_ready: record.index & PACE_PROBE != 0,
                homing_ready: record.index & PACE_HOMING != 0,
                homing_debounce: record.index & PACE_HOMING_DEBOUNCE != 0,
                input_observations: record.index & PACE_INPUT_OBSERVATIONS != 0,
            },
        }),
        _ => None,
    }
}

/// Step counters of one declared actuator as the adapter counts them (pulses only: position resets do not
/// change them).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AxisCounter {
    /// Net steps.
    pub position: i64,
    /// Positive steps.
    pub up: u64,
    /// Negative steps.
    pub down: u64,
}

/// Everything a State keyframe carries besides the axes.
#[derive(Debug, Clone, Default)]
pub struct StateParts {
    /// Pin level bitmap.
    pub pins: [u8; 22],
    /// Temperature channels (centi-degrees, heater on).
    pub channels: Vec<(i64, bool)>,
    /// Known PWM duties (channel, duty, frequency).
    pub pwm: Vec<(u8, u16, u32)>,
}

/// The outgoing side: batching, counters and pace reporting.
pub struct Channel {
    /// Last quadrature measurement (time, count, turn, rpm).
    pub encoder: Option<(u64, u32, u32, f32)>,
    socket: Rc<UnixDatagram>,
    batch: Vec<u8>,
    generation: u32,
    build_id: String,
    /// Declared actuators (slot present) and their counters.
    pub axes: [Option<AxisCounter>; 6],
    all_declarations: String,
    pace_limit: u64,
    pace_reported: Option<(u64, bool)>,
    /// Handshakes the bench supports (from its last Pace control).
    pub support: BenchSupport,
    /// A send found the socket full; the batch waits for writability.
    blocked: bool,
    /// A Probe or Homing cycle is armed: the bench grants short lockstep windows on purpose.
    armed: bool,
}

impl Channel {
    /// Wraps the connected record socket.
    pub fn new(socket: UnixDatagram, generation: u32, build_id: String) -> Self {
        Self {
            encoder: None,
            socket: Rc::new(socket),
            batch: Vec::with_capacity(FLUSH_BYTES),
            generation,
            build_id,
            axes: [None; 6],
            all_declarations: String::new(),
            pace_limit: 0,
            pace_reported: None,
            support: BenchSupport::default(),
            blocked: false,
            armed: false,
        }
    }

    /// A Probe or Homing cycle is armed (the bench grants lockstep windows until it is disarmed).
    pub fn is_armed(&self) -> bool {
        self.armed
    }

    /// Simulated time the board may reach.
    pub fn pace_limit(&self) -> u64 {
        self.pace_limit
    }

    /// Applies a Pace control.
    pub fn set_pace(&mut self, limit_us: u64, support: BenchSupport) {
        self.pace_limit = limit_us;
        self.support = support;
    }

    /// Appends one record (route bench) and flushes a full packet.
    pub fn record(&mut self, kind: u8, index: u8, time_us: u64, payload: &[u8]) {
        put_record(&mut self.batch, kind, index, ROUTE_BENCH, time_us, payload);
        if self.batch.len() >= FLUSH_BYTES {
            self.try_flush();
        }
    }

    /// Hello, the full declarations (`R\n` reset) and a State, as `send_hello` does.
    pub fn hello(&mut self, now_us: u64, parts: &StateParts) {
        let mut payload = Vec::new();
        put16(&mut payload, bench_wire::FORMAT_VERSION);
        put32(&mut payload, self.generation);
        put64(&mut payload, 0);
        put32(&mut payload, RING_SIZE);
        let id = &self.build_id.as_bytes()[..self.build_id.len().min(255)];
        payload.push(id.len() as u8);
        payload.extend_from_slice(id);
        self.record(k::HELLO, 0, now_us, &payload);
        let known = format!("R\n{}", self.all_declarations);
        self.declare(&known, now_us);
        self.state(now_us, parts);
    }

    /// Sends declaration lines (`R\n` first resets the bench's table); split at line ends below 800 bytes.
    pub fn declare(&mut self, text: &str, now_us: u64) {
        if let Some(rest) = text.strip_prefix("R\n") {
            rest.clone_into(&mut self.all_declarations);
        } else {
            self.all_declarations.push_str(text);
        }
        let bytes = text.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            let mut end = bytes.len().min(at + 800);
            if end < bytes.len() {
                if let Some(line) = bytes[at..end].iter().rposition(|b| *b == b'\n') {
                    end = at + line + 1;
                }
            }
            let chunk = bytes[at..end].to_vec();
            self.record(k::DECLARE, 0, now_us, &chunk);
            at = end;
        }
    }

    /// A State keyframe from the counters and `parts`.
    pub fn state(&mut self, now_us: u64, parts: &StateParts) {
        let axes = (0u8..)
            .zip(self.axes)
            .filter_map(|(axis, c)| {
                c.map(|c| AxisTotals { axis, position: c.position, up: c.up, down: c.down })
            })
            .collect();
        let state = FullState {
            axes,
            pins: parts.pins,
            channels: parts
                .channels
                .iter()
                .map(|(centi, heater)| ChannelState { centi: *centi, heater: u8::from(*heater) })
                .collect(),
            pwm: parts
                .pwm
                .iter()
                .map(|(channel, duty, frequency)| PwmState {
                    channel: *channel,
                    duty: *duty,
                    frequency: *frequency,
                })
                .collect(),
        };
        let body = encode_state(&state, bench_wire::FORMAT_VERSION);
        let mut payload = Vec::with_capacity(body.len() + 2);
        put16(&mut payload, body.len() as u16);
        payload.extend_from_slice(&body);
        self.record(k::STATE, 0, now_us, &payload);
    }

    /// A Move record for `piece` starting at `start_us`; updates the counters of the actuators it moves.
    pub fn piece(&mut self, start_us: u64, piece: &MovePiece) {
        if piece.deltas == [0; 6] {
            return;
        }
        let mut payload = Vec::with_capacity(16);
        let mask = bench_wire::moves::encode(piece, &mut payload);
        for (slot, delta) in piece.deltas.iter().enumerate() {
            if let Some(counter) = self.axes[slot].as_mut() {
                counter.position += i64::from(*delta);
                if *delta > 0 {
                    counter.up += u64::from(delta.unsigned_abs());
                } else {
                    counter.down += u64::from(delta.unsigned_abs());
                }
            }
        }
        self.record(k::MOVE, mask, start_us, &payload);
    }

    /// A Pin record.
    pub fn pin(&mut self, now_us: u64, pin: u8, level: bool) {
        self.record(k::PIN, pin, now_us, &[u8::from(level)]);
    }

    /// A Duty record.
    pub fn duty(&mut self, now_us: u64, channel: u8, duty: u16, frequency: u32) {
        let mut payload = Vec::with_capacity(6);
        put16(&mut payload, duty);
        put32(&mut payload, frequency);
        self.record(k::DUTY, channel, now_us, &payload);
    }

    /// A Temp record.
    pub fn temperature(&mut self, now_us: u64, channel: u8, centi: i32, heater: bool) {
        let mut payload = Vec::with_capacity(5);
        put32(&mut payload, centi as u32);
        payload.push(u8::from(heater));
        self.record(k::TEMP, channel, now_us, &payload);
    }

    /// A Tool record (M6 T).
    pub fn tool(&mut self, now_us: u64, tool: i16) {
        self.record(k::TOOL, 0, now_us, &(tool as u16).to_le_bytes());
    }

    /// An Input acknowledgement (`report_input`).
    pub fn input_report(&mut self, now_us: u64, pin: u8, report: InputReport) {
        let mut payload = vec![report.level, u8::from(report.read)];
        if self.support.input_observations {
            put64(&mut payload, report.command_id);
            put64(&mut payload, report.requested_at);
            put64(&mut payload, report.observed_at);
            self.record(k::INPUT, pin, now_us, &payload);
            return;
        }
        if report.read || report.level == 2 {
            if report.level == 2 {
                payload[0] = 0;
            }
            self.record(k::INPUT, pin, now_us, &payload);
        }
    }

    /// Echo of an input drain fence.
    pub fn input_drain(&mut self, now_us: u64, payload: &[u8]) {
        self.record(k::INPUT_DRAIN, 0, now_us, payload);
    }

    /// Probe arm (`Some(feed)`) or disarm (`None`) for `token` on `pin`.
    pub fn probe(&mut self, now_us: u64, pin: u8, token: u32, feed_um_s: Option<u32>) {
        let mut payload = Vec::with_capacity(8);
        put32(&mut payload, token);
        if let Some(feed) = feed_um_s {
            put32(&mut payload, feed);
        }
        self.armed = feed_um_s.is_some();
        self.record(k::PROBE, pin, now_us, &payload);
    }

    /// Homing arm (`Some`) or disarm (`None`).
    pub fn homing(&mut self, now_us: u64, token: u32, arm: Option<HomingArm>) {
        let mut payload = Vec::with_capacity(14);
        put32(&mut payload, token);
        if let Some(arm) = arm {
            put32(&mut payload, arm.feed_um_s);
            payload.push(arm.axes);
            payload.push(u8::from(arm.backing_off));
            if self.support.homing_debounce {
                put32(&mut payload, arm.debounce_polls);
            }
        }
        self.armed = arm.is_some();
        self.record(k::HOMING, 0, now_us, &payload);
    }

    /// A Pace report when held or the limit changed (or `force`), as `report_pace` does (occupancy 0).
    pub fn report_pace(&mut self, now_us: u64, force: bool) {
        let held = now_us >= self.pace_limit;
        if !force && self.pace_reported == Some((self.pace_limit, held)) {
            return;
        }
        self.pace_reported = Some((self.pace_limit, held));
        let mut payload = Vec::with_capacity(13);
        put64(&mut payload, self.pace_limit);
        payload.push(u8::from(held));
        put32(&mut payload, 0);
        self.record(k::PACE, 0, now_us, &payload);
    }

    /// Sends the pending batch without waiting; on a full socket the batch is kept.
    pub fn try_flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        match self.socket.try_send(&self.batch) {
            Ok(_) => {
                self.blocked = false;
                self.batch.clear();
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => self.blocked = true,
            // A closed channel or oversize packet: the adapter counts the loss and goes on.
            Err(_) => self.batch.clear(),
        }
    }

    /// The socket, to await readiness without holding the board state.
    pub fn socket(&self) -> Rc<UnixDatagram> {
        Rc::clone(&self.socket)
    }

    /// A send is waiting for the socket.
    pub fn is_blocked(&self) -> bool {
        self.blocked
    }

    /// Bytes waiting in the batch.
    pub fn pending_bytes(&self) -> usize {
        self.batch.len()
    }

    /// Receives every control packet available now (non-blocking).
    pub fn receive_now(&self) -> io::Result<Vec<Control>> {
        let mut controls = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            match self.socket.try_recv(&mut buffer) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(n) => controls.extend(parse_controls(&buffer[..n])),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(controls),
                Err(error) => return Err(error),
            }
        }
    }
}

/// One Input acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputReport {
    /// 0, 1, or 2 (released).
    pub level: u8,
    /// The firmware read the forced level.
    pub read: bool,
    /// Command id.
    pub command_id: u64,
    /// Request time.
    pub requested_at: u64,
    /// Observation time.
    pub observed_at: u64,
}

/// A homing arm announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomingArm {
    /// Feed, milli-units per second.
    pub feed_um_s: u32,
    /// Axes bitmap.
    pub axes: u8,
    /// Retract move.
    pub backing_off: bool,
    /// Debounce polls of 10 ms.
    pub debounce_polls: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_controls() {
        let mut packet = Vec::new();
        put_record(&mut packet, k::PACE, PACE_PROBE | PACE_HOMING, 1, 0, &500u64.to_le_bytes());
        put_record(&mut packet, k::INPUT, 7, 1, 42, &[1]);
        put_record(&mut packet, k::INPUT, 8, 1, 43, &[2]);
        put_record(&mut packet, k::PROBE, 255, 1, 0, &9u32.to_le_bytes());
        put_record(&mut packet, k::HELLO, 0, 1, 0, &[]);
        put_record(&mut packet, k::INPUT, 9, 1, 0, &[3]);
        let controls = parse_controls(&packet);
        assert_eq!(controls.len(), 5, "the bad input level is ignored");
        assert!(
            matches!(controls[0], Control::Pace { limit_us: 500, support } if support.probe_ready && support.homing_ready && !support.homing_debounce)
        );
        assert_eq!(controls[1], Control::Input { pin: 7, level: Some(true), requested_at: 42 });
        assert_eq!(controls[2], Control::Input { pin: 8, level: None, requested_at: 43 });
        assert_eq!(controls[3], Control::ProbeReady { pin: 255, token: 9 });
        assert_eq!(controls[4], Control::Hello);
        assert!(parse_controls(&[1, 2, 3]).is_empty());
    }
}
