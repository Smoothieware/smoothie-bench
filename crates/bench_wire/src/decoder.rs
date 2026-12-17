//! Per-board decoder (spec 02 sections 2.6 to 2.12, 2.15): records to events, with declaration tracking, time
//! rules, loss handling and keyframe verification.
use crate::body::{HelloBody, PaceReport};
use crate::bytes::{get16, get32, get64};
use crate::declare;
use crate::event::{
    ActuatorTotals, BenchEvent, BenchEventKind, BoardFullState, BoardSlot, Generation, InputObservation,
    PwmChannel, RingLevel, ThermalChannelIndex,
};
use crate::packet::{validate_packet, RecordIter, RecordView};
use crate::record_kind as k;
use crate::state::decode_state;
use bench_types::warning::{self, Warning, WarningSeverity};
use bench_types::{ActuatorId, PinIndex, SimTime};
use std::collections::BTreeSet;
mod part;
pub use part::{Checkpoint, DecodeOutput, DecoderCounters};

/// Constant-time set of byte values (replaces a `BTreeSet<u8>` probed on every record).
#[derive(Default)]
struct ByteSet([u64; 4]);

impl ByteSet {
    fn clear(&mut self) {
        self.0 = [0; 4];
    }
    fn insert(&mut self, v: u8) {
        self.0[usize::from(v >> 6)] |= 1 << (v & 63);
    }
    fn contains(&self, v: u8) -> bool {
        self.0[usize::from(v >> 6)] >> (v & 63) & 1 != 0
    }
}

/// Decoder for one board and generation.
#[allow(clippy::struct_excessive_bools)]
pub struct Decoder {
    slot: BoardSlot,
    generation: Generation,
    format: u16,
    first_record: bool,
    stopped: bool,
    cursor: u64,
    event_ordinal: u64,
    ring_capacity: u32,
    thermal_count: u8,
    actuators: ByteSet,
    pins: ByteSet,
    out_pins: ByteSet,
    pwm: ByteSet,
    sums: [(i64, u64, u64); 6],
    pin_levels: [Option<bool>; 176],
    duty: [Option<u16>; 8],
    lost_since_state: bool,
    adopt_next: bool,
    warned: BTreeSet<(&'static str, u16)>,
    declarations: String,
    last_state: Vec<u8>,
    watermark: Option<u64>,
    /// Counters.
    pub counters: DecoderCounters,
}

impl Decoder {
    /// A decoder for `generation` of board `slot`; the format is 1 until a `Hello` arrives.
    #[must_use]
    pub fn new(slot: BoardSlot, generation: Generation) -> Self {
        Self {
            slot,
            generation,
            format: 1,
            first_record: true,
            stopped: false,
            cursor: 0,
            event_ordinal: 0,
            ring_capacity: 0,
            thermal_count: 0,
            actuators: ByteSet::default(),
            pins: ByteSet::default(),
            out_pins: ByteSet::default(),
            pwm: ByteSet::default(),
            sums: [(0, 0, 0); 6],
            pin_levels: [None; 176],
            duty: [None; 8],
            lost_since_state: false,
            adopt_next: false,
            warned: BTreeSet::new(),
            declarations: String::new(),
            last_state: Vec::new(),
            watermark: None,
            counters: DecoderCounters::default(),
        }
    }

    /// Channel format in use (1 until a `Hello` says 2).
    #[must_use]
    pub fn format(&self) -> u16 {
        self.format
    }

    /// Latest held-at-limit watermark seen (microseconds).
    #[must_use]
    pub fn watermark(&self) -> Option<SimTime> {
        self.watermark.map(SimTime)
    }

    /// True after a generation mismatch: nothing more is decoded until a new decoder is built.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// Snapshot for [`Self::restore`].
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            board: self.slot,
            generation: self.generation,
            format: self.format,
            declarations: self.declarations.clone(),
            last_state: self.last_state.clone(),
            cursor: SimTime(self.cursor),
            event_ordinal: self.event_ordinal,
        }
    }

    /// Continues a generation from `checkpoint`; the next keyframe is adopted without a divergence check.
    #[must_use]
    pub fn restore(checkpoint: &Checkpoint) -> Self {
        let mut decoder = Self::new(checkpoint.board, checkpoint.generation);
        decoder.format = checkpoint.format;
        decoder.first_record = false;
        decoder.cursor = checkpoint.cursor.0;
        decoder.event_ordinal = checkpoint.event_ordinal;
        decoder.adopt_next = true;
        let mut sink = DecodeOutput::default();
        decoder.apply_declarations(&checkpoint.declarations, &mut sink);
        decoder.last_state.clone_from(&checkpoint.last_state);
        decoder
    }

    fn event(&self, time: u64, kind: BenchEventKind) -> BenchEvent {
        BenchEvent { board: self.slot, generation: self.generation, time: SimTime(time), kind, ordinal: 0 }
    }

    fn warn_once(&mut self, out: &mut DecodeOutput, code: &'static str, key: u16, message: String) {
        if self.warned.insert((code, key)) {
            out.warnings.push(self.warning(code, message));
        }
    }

    fn warning(&self, code: &str, message: String) -> Warning {
        let severity = warning::ALL_WARNING_CODES
            .iter()
            .find(|(c, _)| *c == code)
            .map_or(WarningSeverity::Caution, |(_, s)| *s);
        Warning { code: code.into(), severity, subject: Some(format!("board{}", self.slot)), message }
    }

    /// Decodes one packet from the firmware.
    pub fn decode_packet(&mut self, bytes: &[u8], out: &mut DecodeOutput) {
        if self.stopped {
            return;
        }
        let first = out.events.len();
        self.decode_packet_inner(bytes, out);
        for event in &mut out.events[first..] {
            self.event_ordinal += 1;
            event.ordinal = self.event_ordinal;
        }
    }

    fn decode_packet_inner(&mut self, bytes: &[u8], out: &mut DecodeOutput) {
        self.counters.packets += 1;
        if let Err(reason) = validate_packet(bytes) {
            self.counters.packets_rejected += 1;
            self.lost_since_state = true;
            out.events.push(self.event(
                self.cursor,
                BenchEventKind::PacketRejected {
                    reason,
                    bytes: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                },
            ));
            out.warnings.push(self.warning(
                warning::INGEST_MALFORMED_PACKET,
                format!("packet of {} bytes rejected: {reason:?}", bytes.len()),
            ));
            return;
        }
        for record in RecordIter::new(bytes) {
            if self.stopped {
                return;
            }
            self.record(&record, out);
        }
    }

    fn timed(&mut self, record: &RecordView<'_>, out: &mut DecodeOutput) -> u64 {
        if record.time_us < self.cursor {
            let clamp = self.cursor - record.time_us;
            self.counters.time_clamped += 1;
            self.counters.max_clamp_us = self.counters.max_clamp_us.max(clamp);
            if clamp > 100 {
                self.warn_once(
                    out,
                    warning::INGEST_TIME_CLAMPED,
                    0,
                    format!("record stamped {clamp} us in the past was clamped"),
                );
            }
            self.cursor
        } else {
            self.cursor = record.time_us;
            record.time_us
        }
    }

    fn bad(&mut self, record: &RecordView<'_>, out: &mut DecodeOutput) {
        self.counters.records_bad += 1;
        self.warn_once(
            out,
            warning::INGEST_BAD_RECORD,
            u16::from(record.kind),
            format!("record kind {} has a payload of {} bytes", record.kind, record.payload.len()),
        );
    }

    fn undeclared(&mut self, out: &mut DecodeOutput, what: &str, index: u8) {
        let key = u16::from(index) | if what == "pin" { 0x100 } else { 0x200 };
        self.warn_once(
            out,
            warning::INGEST_UNDECLARED_INDEX,
            key,
            format!("{what} {index} used before its declaration"),
        );
    }

    fn first_record_check(&mut self, record: &RecordView<'_>, out: &mut DecodeOutput) {
        if !std::mem::take(&mut self.first_record) {
            return;
        }
        match record.kind {
            k::HELLO => {
                if let Some(hello) = HelloBody::parse(record.payload) {
                    if hello.generation != self.generation {
                        self.stopped = true;
                        out.warnings.push(self.warning(
                            warning::INGEST_GENERATION_MISMATCH,
                            format!(
                                "firmware announced generation {}, channel attached as {}",
                                hello.generation, self.generation
                            ),
                        ));
                    }
                }
            }
            k::DECLARE if !record.payload.starts_with(b"R\n") => {
                out.warnings.push(self.warning(
                    warning::INGEST_NO_RESTART_MARKER,
                    "first declaration text lacks the R marker".into(),
                ));
            }
            _ => {}
        }
    }

    fn apply_declarations(&mut self, text: &str, out: &mut DecodeOutput) {
        let declared = declare::parse(text, &mut self.thermal_count);
        for line in &declared.bad {
            if self.warned.len() < 64 {
                out.warnings.push(
                    self.warning(warning::INGEST_BAD_DECLARATION, format!("bad declaration line: {line:?}")),
                );
            }
        }
        for kind in declared.events {
            match &kind {
                BenchEventKind::DeclarationsReset => {
                    self.actuators.clear();
                    self.pins.clear();
                    self.out_pins.clear();
                    self.pwm.clear();
                }
                BenchEventKind::ActuatorDeclared(a) => {
                    self.actuators.insert(a.actuator.0);
                }
                BenchEventKind::PinDeclared(p) => {
                    self.pins.insert(p.pin.0);
                    if p.direction == crate::event::PinDirection::Out {
                        self.out_pins.insert(p.pin.0);
                    }
                }
                BenchEventKind::PwmDeclared { channel, .. } => {
                    self.pwm.insert(channel.0);
                }
                _ => {}
            }
            out.events.push(self.event(self.cursor, kind));
        }
    }

    fn record(&mut self, record: &RecordView<'_>, out: &mut DecodeOutput) {
        self.first_record_check(record, out);
        if self.stopped {
            return;
        }
        if record.route & 1 == 0 {
            self.counters.records_bad += 1;
            return;
        }
        self.counters.records += 1;
        let p = record.payload;
        match record.kind {
            k::STEP if p.len() == 1 && record.index < 6 => {
                let t = self.timed(record, out);
                if !self.actuators.contains(record.index) {
                    self.undeclared(out, "actuator", record.index);
                }
                let positive = p[0] != 0;
                let sum = &mut self.sums[usize::from(record.index)];
                if positive {
                    sum.0 += 1;
                    sum.1 += 1;
                } else {
                    sum.0 -= 1;
                    sum.2 += 1;
                }
                out.events.push(
                    self.event(t, BenchEventKind::Step { actuator: ActuatorId(record.index), positive }),
                );
            }
            k::PIN if p.len() == 1 && record.index < PinIndex::COUNT => {
                let t = self.timed(record, out);
                if !self.pins.contains(record.index) {
                    self.undeclared(out, "pin", record.index);
                }
                self.pin_levels[usize::from(record.index)] = Some(p[0] != 0);
                out.events.push(
                    self.event(t, BenchEventKind::PinLevel { pin: PinIndex(record.index), level: p[0] != 0 }),
                );
            }
            k::TEMP if p.len() == 5 => {
                let t = self.timed(record, out);
                if record.index >= self.thermal_count {
                    self.undeclared(out, "thermal channel", record.index);
                }
                let centi = i32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                out.events.push(self.event(
                    t,
                    BenchEventKind::Temperature {
                        channel: ThermalChannelIndex(record.index),
                        celsius: centi as f32 / 100.0,
                        heater_on: p[4] != 0,
                    },
                ));
            }
            k::DIFF => {
                let t = self.timed(record, out);
                self.unexpected(record.kind, out);
                out.events.push(self.event(t, BenchEventKind::Unexpected { kind: record.kind, count: 1 }));
            }
            k::STATE => self.state(p, out),
            k::DROPPED if p.len() == 4 => {
                let t = self.timed(record, out);
                self.lost_since_state = true;
                self.counters.dropped_records += 1;
                out.hello_due |= self.format >= 2;
                out.warnings.push(
                    self.warning(warning::INGEST_DROPPED, format!("firmware dropped {} events", get32(p))),
                );
                out.events.push(self.event(t, BenchEventKind::Dropped { count: get32(p) }));
            }
            k::DECLARE if !p.is_empty() && p.len() <= 800 => match std::str::from_utf8(p) {
                Ok(text) => {
                    if text.starts_with("R\n") {
                        self.declarations.clear();
                    }
                    self.declarations.push_str(text);
                    self.apply_declarations(text, out);
                }
                Err(_) => self.bad(record, out),
            },
            k::DUTY if p.len() == 6 && record.index < 8 => {
                let t = self.timed(record, out);
                if !self.pwm.contains(record.index) {
                    self.undeclared(out, "pwm channel", record.index);
                }
                let raw = get16(p);
                self.duty[usize::from(record.index)] = Some(raw);
                out.events.push(self.event(
                    t,
                    BenchEventKind::Duty {
                        channel: PwmChannel(record.index),
                        duty: f32::from(raw) / 65535.0,
                        frequency_hz: get32(&p[2..]),
                    },
                ));
            }
            k::TOOL if p.len() == 2 => {
                let t = self.timed(record, out);
                out.events.push(
                    self.event(t, BenchEventKind::ToolSelected { tool: i16::from_le_bytes([p[0], p[1]]) }),
                );
            }
            k::INPUT
                if p.len() == 26
                    && record.index < PinIndex::COUNT
                    && p[0] <= 2
                    && p[1] <= 1
                    && !(p[0] == 2 && p[1] == 1)
                    && get64(&p[2..]) != 0 =>
            {
                let t = self.timed(record, out);
                out.events.push(self.event(
                    t,
                    BenchEventKind::InputObservation(InputObservation {
                        pin: PinIndex(record.index),
                        level: p[0],
                        first_read: p[1] == 1,
                        command_id: get64(&p[2..]),
                        requested_at: SimTime(get64(&p[10..])),
                        observed_at: SimTime(get64(&p[18..])),
                    }),
                ));
            }
            k::INPUT if p.len() == 2 && record.index < PinIndex::COUNT => {
                let pin = PinIndex(record.index);
                if p[1] == 1 {
                    let t = self.timed(record, out);
                    out.events.push(self.event(t, BenchEventKind::InputApplied { pin, level: p[0] != 0 }));
                } else {
                    out.events.push(self.event(self.cursor, BenchEventKind::InputReleased { pin }));
                }
            }
            k::PROBE if (p.len() == 4 || p.len() == 8) && record.index < PinIndex::COUNT && get32(p) != 0 => {
                let t = self.timed(record, out);
                out.events.push(self.event(
                    t,
                    BenchEventKind::ProbeCycle {
                        pin: PinIndex(record.index),
                        token: get32(p),
                        feed_um_s: (p.len() == 8).then(|| get32(&p[4..])),
                    },
                ));
            }
            k::HOMING
                if record.index == 0
                    && (p.len() == 4 || (matches!(p.len(), 10 | 14) && p[8] != 0 && p[9] <= 1))
                    && get32(p) != 0 =>
            {
                let t = self.timed(record, out);
                let token = get32(p);
                out.events.push(self.event(
                    t,
                    BenchEventKind::HomingCycle {
                        token,
                        motion: (p.len() >= 10).then(|| crate::event::HomingMotion {
                            axes: p[8],
                            feed_milli_units_s: get32(&p[4..]),
                            backing_off: p[9] == 1,
                        }),
                    },
                ));
                if p.len() == 14 {
                    out.events.push(
                        self.event(t, BenchEventKind::HomingDebounce { token, polls: get32(&p[10..]) }),
                    );
                }
            }
            k::PACE if p.len() == 9 || p.len() == 13 => {
                if (p.len() == 13) != (self.format >= 2) {
                    self.warn_once(
                        out,
                        warning::INGEST_FORMAT_MISMATCH,
                        12,
                        format!("Pace of {} bytes under format {}", p.len(), self.format),
                    );
                }
                let t = self.timed(record, out);
                if let Some(report) = PaceReport::parse(p) {
                    if report.held {
                        self.watermark = Some(report.limit_us);
                    }
                    let ring = (p.len() == 13).then_some(RingLevel {
                        occupancy: report.ring_occupancy,
                        capacity: self.ring_capacity,
                    });
                    out.events.push(self.event(
                        t,
                        BenchEventKind::PaceReport {
                            limit: SimTime(report.limit_us),
                            held: report.held,
                            ring,
                        },
                    ));
                }
            }
            k::HELLO => match HelloBody::parse(p).filter(|h| p.len() == 19 + h.build_id.len()) {
                Some(hello) => {
                    if hello.format != self.format {
                        self.format = hello.format;
                    }
                    self.ring_capacity = hello.ring_capacity;
                    out.events.push(self.event(
                        self.cursor,
                        BenchEventKind::Hello {
                            format: hello.format,
                            generation: hello.generation,
                            boot_time: SimTime(hello.boot_sim_time_us),
                            ring_capacity: hello.ring_capacity,
                            build_id: hello.build_id,
                        },
                    ));
                }
                None => self.bad(record, out),
            },
            k::INPUT_DRAIN if p.len() == 10 && record.index == 0 && get64(p) != 0 => {
                out.input_drains.push(get64(p));
            }
            k::MOVE => match crate::moves::decode(record.index, p) {
                Some(piece) => {
                    let t = self.timed(record, out);
                    for (slot, delta) in (0u8..).zip(piece.deltas) {
                        if delta == 0 {
                            continue;
                        }
                        if !self.actuators.contains(slot) {
                            self.undeclared(out, "actuator", slot);
                        }
                        let sum = &mut self.sums[usize::from(slot)];
                        sum.0 += i64::from(delta);
                        if delta > 0 {
                            sum.1 += u64::from(delta.unsigned_abs());
                        } else {
                            sum.2 += u64::from(delta.unsigned_abs());
                        }
                    }
                    out.events.push(self.event(t, BenchEventKind::Move(piece)));
                }
                None => self.bad(record, out),
            },
            k::MODEL | 0 | 18..=255 => {
                self.unexpected(record.kind, out);
                out.events.push(
                    self.event(self.cursor, BenchEventKind::Unexpected { kind: record.kind, count: 1 }),
                );
            }
            _ => self.bad(record, out),
        }
    }

    fn unexpected(&mut self, kind: u8, out: &mut DecodeOutput) {
        self.counters.records_unexpected += 1;
        self.warn_once(
            out,
            warning::INGEST_UNEXPECTED_KIND,
            u16::from(kind),
            format!("record kind {kind} is not used by the bench"),
        );
    }
}
