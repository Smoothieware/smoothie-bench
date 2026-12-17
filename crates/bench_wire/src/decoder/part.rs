//! Part of `decoder`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// Plain counters of one decoder (single threaded).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DecoderCounters {
    /// Packets decoded.
    pub packets: u64,
    /// Packets rejected whole.
    pub packets_rejected: u64,
    /// Records decoded into events.
    pub records: u64,
    /// Records skipped for a bad payload size or route.
    pub records_bad: u64,
    /// Records of unexpected kinds.
    pub records_unexpected: u64,
    /// Timed records clamped to the cursor.
    pub time_clamped: u64,
    /// Largest clamp in microseconds.
    pub max_clamp_us: u64,
    /// Keyframes that matched exactly.
    pub keyframes_verified: u64,
    /// Keyframes that differed with loss since the previous one.
    pub keyframes_uncertain: u64,
    /// Keyframes that differed without loss.
    pub keyframes_diverged: u64,
    /// `Dropped` records.
    pub dropped_records: u64,
}

/// What one call produced.
#[derive(Debug, Default)]
pub struct DecodeOutput {
    /// Events in order.
    pub events: Vec<BenchEvent>,
    /// Warnings raised.
    pub warnings: Vec<Warning>,
    /// A format 2 `Hello` request is due (a `Dropped` was seen).
    pub hello_due: bool,
    /// Receipt tokens for the final input writes. These are control evidence without a motion event position.
    pub input_drains: Vec<u64>,
}

/// State needed to continue a generation in a new decoder (spec 02 2.13.4).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Checkpoint {
    /// Board slot.
    pub board: BoardSlot,
    /// Generation.
    pub generation: Generation,
    /// Channel format.
    pub format: u16,
    /// Whole `Declare` text of the generation.
    pub declarations: String,
    /// Last `State` payload (with its length prefix).
    pub last_state: Vec<u8>,
    /// Ordering cursor.
    pub cursor: SimTime,
    /// Number of events already decoded in this generation.
    #[serde(default)]
    pub event_ordinal: u64,
}

impl Decoder {
    pub(super) fn state(&mut self, payload: &[u8], out: &mut DecodeOutput) {
        let body = payload.get(2..).filter(|b| payload.len() >= 2 && usize::from(get16(payload)) == b.len());
        let Some(state) = body.and_then(|b| decode_state(b, self.format)) else {
            self.counters.records_bad += 1;
            self.warn_once(
                out,
                warning::INGEST_BAD_RECORD,
                u16::from(k::STATE),
                "State body does not decode".into(),
            );
            return;
        };
        // Reuse the buffer: one State keyframe per few seconds would otherwise allocate each time.
        self.last_state.clear();
        self.last_state.extend_from_slice(payload);
        let mut differences = Vec::new();
        for axis in &state.axes {
            let Some(sum) = self.sums.get(usize::from(axis.axis)) else { continue };
            if (sum.0, sum.1, sum.2) != (axis.position, axis.up, axis.down) {
                differences.push(format!(
                    "actuator {}: firmware {}/{}/{}, decoded {}/{}/{}",
                    axis.axis, axis.position, axis.up, axis.down, sum.0, sum.1, sum.2
                ));
            }
        }
        for pin in (0..PinIndex::COUNT).filter(|p| self.out_pins.contains(*p)) {
            if let Some(level) = self.pin_levels[usize::from(pin)] {
                let bit = state.pins[usize::from(pin) / 8] >> (pin % 8) & 1 != 0;
                if bit != level {
                    differences.push(format!("pin {pin}: firmware {bit}, decoded {level}"));
                }
            }
        }
        if self.format >= 2 {
            for pwm in &state.pwm {
                if let Some(Some(last)) = self.duty.get(usize::from(pwm.channel)) {
                    if *last != pwm.duty {
                        differences
                            .push(format!("pwm {}: firmware {}, decoded {last}", pwm.channel, pwm.duty));
                    }
                }
            }
        }
        if differences.is_empty() || self.adopt_next {
            self.counters.keyframes_verified += 1;
        } else if self.lost_since_state {
            self.counters.keyframes_uncertain += 1;
        } else {
            self.counters.keyframes_diverged += 1;
            out.warnings.push(self.warning(warning::STREAM_STATE_DIVERGENCE, differences.join("; ")));
        }
        for axis in &state.axes {
            if let Some(sum) = self.sums.get_mut(usize::from(axis.axis)) {
                *sum = (axis.position, axis.up, axis.down);
            }
        }
        self.lost_since_state = false;
        self.adopt_next = false;
        let full = BoardFullState {
            actuators: state
                .axes
                .iter()
                .map(|a| ActuatorTotals {
                    actuator: ActuatorId(a.axis),
                    position: a.position,
                    up: a.up,
                    down: a.down,
                })
                .collect(),
            pins: state.pins.to_vec(),
            channels: state.channels.iter().map(|c| (c.centi as f32 / 100.0, c.heater != 0)).collect(),
            pwm: (self.format >= 2).then(|| {
                state
                    .pwm
                    .iter()
                    .map(|w| (PwmChannel(w.channel), f32::from(w.duty) / 65535.0, w.frequency))
                    .collect()
            }),
        };
        out.events.push(self.event(self.cursor, BenchEventKind::FullState(Box::new(full))));
    }
}
