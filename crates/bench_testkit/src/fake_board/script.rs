//! Scripts a fake board plays (plan 02 step 2.6).

/// Fault injected into the packet stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    /// The next packet is not sent.
    DropBatch,
    /// A packet whose record header lies about its payload length.
    Malformed,
    /// A packet cut in the middle of a record.
    Truncated,
    /// A packet larger than the reader's buffer.
    Oversized,
    /// A step record with a 3-byte payload.
    BadPayloadSize,
    /// A record of kind 200.
    UnknownKind,
    /// A timed record this many microseconds before the previous one.
    RingInversion {
        /// How far back.
        us: u64,
    },
}

/// One scripted action.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptStep {
    /// Constant-rate move of every actuator to `target_steps` (absolute); the largest delta runs at `feed`.
    MoveLinear {
        /// Absolute targets per actuator (6).
        target_steps: [i64; 6],
        /// Steps per second of the longest axis.
        feed_steps_per_s: f64,
    },
    /// Steps one actuator until the bench forces `pin` to `level`, or `max_steps`.
    MoveUntilInput {
        /// Actuator 0..5.
        actuator: u8,
        /// True for positive steps.
        direction: bool,
        /// Steps per second.
        rate_steps_per_s: f64,
        /// Pin watched.
        pin: u8,
        /// Level that stops the move.
        level: bool,
        /// Safety limit.
        max_steps: u64,
    },
    /// Output pin change.
    SetOutput {
        /// Pin index.
        pin: u8,
        /// Level.
        level: bool,
    },
    /// PWM duty change (format 2).
    SetDuty {
        /// Channel.
        channel: u8,
        /// Raw duty 0..65535.
        duty: u16,
        /// Hz.
        frequency_hz: u32,
    },
    /// Temperature report.
    SetTemperature {
        /// Channel.
        channel: u8,
        /// Centi-degrees.
        centi_celsius: i32,
        /// Heater state.
        heater: bool,
    },
    /// Tool selection.
    SelectTool(i16),
    /// Time passes.
    Dwell {
        /// Microseconds.
        us: u64,
    },
    /// Inject a fault.
    Fault(FaultKind),
    /// End the generation.
    Restart,
}

/// Everything a fake board plays.
#[derive(Debug, Clone)]
pub struct BoardScript {
    /// Channel format 1 or 2.
    pub format: u16,
    /// Generation announced in `Hello`.
    pub generation: u32,
    /// Declaration text (lines of the declaration language), sent first.
    pub declarations: String,
    /// Actions.
    pub steps: Vec<ScriptStep>,
    /// Microseconds of simulated time between keyframes.
    pub keyframe_us: u64,
    /// Scenario key `ring_capacity_records` (plan 12 AR-27): event records the board's capture ring holds before
    /// the reader drains it; on overflow the oldest are dropped and a `DROPPED` record reports the count. `None`:
    /// no ring (records go straight to the channel).
    pub ring_capacity_records: Option<usize>,
    /// Scenario key `reader_stall_ms`: wall time after the first grant during which the ring is not drained.
    pub reader_stall_ms: u64,
    /// Scenario key `emit_rate_records_per_us`: the firmware's background record stream, records per µs of
    /// simulated time, on top of the scripted events: while the script runs, the board emits a status record
    /// (a channel 0 temperature report at its last value) every `1 / rate` µs of granted time. A grant window
    /// of `window_us` then puts about `window_us * rate` records into the capture ring at once, so a window
    /// larger than `ring_capacity_records / rate` overflows it. `None`: only the scripted events.
    pub emit_rate_records_per_us: Option<f64>,
    /// Like the firmware, report each ceiling with a `PACE` record (held) once every event up to it was sent
    /// (the simulator grants the next window only after a report). Ring mode only; off by default.
    pub pace_reports: bool,
}

impl BoardScript {
    /// A script with one actuator declared on pins PA0/PA1 at 80 steps per mm.
    #[must_use]
    pub fn new(format: u16, steps: Vec<ScriptStep>) -> Self {
        Self {
            format,
            generation: 1,
            declarations: "R\nA x alpha PA0 PA1 0 80\n".to_string(),
            steps,
            keyframe_us: 10_000,
            ring_capacity_records: None,
            reader_stall_ms: 0,
            emit_rate_records_per_us: None,
            pace_reports: false,
        }
    }
}
