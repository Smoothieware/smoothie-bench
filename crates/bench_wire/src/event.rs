//! The bench event vocabulary (spec 02 section 2.4): everything downstream consumes these types, not bytes.
use bench_types::{ActuatorId, PinIndex, SimTime};
use serde::{Deserialize, Serialize};

/// Index of a board within a machine (board0 is 0).
pub type BoardSlot = u8;
/// One firmware process run of one board.
pub type Generation = u32;

/// PWM channel, `timer * 4 + channel`, valid below 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PwmChannel(pub u8);
/// Thermal channel in declaration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ThermalChannelIndex(pub u8);

/// Why a generation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GenerationEndReason {
    /// End of file or connection reset on the channel.
    Eof,
    /// Replaced by a newer channel of the same board.
    Reset,
    /// Stopped on request.
    Stopped,
    /// The firmware process crashed.
    Crashed,
}

/// Why a packet was rejected whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PacketRejectReason {
    /// Shorter than a record header at some offset, or cut by the receiver (`MSG_TRUNC`).
    Truncated,
    /// A record header does not fit in the packet.
    HeaderOverrun,
    /// A record's payload length runs past the packet.
    PayloadOverrun,
}

/// Pin direction from an `N` declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinDirection {
    /// The firmware reads the pin.
    In,
    /// The firmware drives the pin.
    Out,
}

/// A stepper actuator from an `A` line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActuatorDeclaration {
    /// Slot 0..=5.
    pub actuator: ActuatorId,
    /// `x`..`c` in slot order.
    pub axis_letter: char,
    /// `alpha`..`zeta`.
    pub name: String,
    /// Step pin.
    pub step_pin: PinIndex,
    /// Direction pin.
    pub dir_pin: PinIndex,
    /// Direction pin inverted.
    pub dir_inverted: bool,
    /// Steps per mm (per degree for rotary).
    pub steps_per_mm: f64,
}

/// A pin from an `N` line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinDeclaration {
    /// Pin number.
    pub pin: PinIndex,
    /// Name as the firmware prints it.
    pub name: String,
    /// Direction.
    pub direction: PinDirection,
}

/// A thermal channel from a `C` line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThermalChannelDeclaration {
    /// Channel number.
    pub channel: ThermalChannelIndex,
    /// Sensor name.
    pub sensor: String,
    /// Heater pin name.
    pub heater_pin: String,
}

/// Per-actuator totals of a keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActuatorTotals {
    /// Actuator slot.
    pub actuator: ActuatorId,
    /// Position in steps.
    pub position: i64,
    /// Positive steps since the generation started.
    pub up: u64,
    /// Negative steps since the generation started.
    pub down: u64,
}

/// A decoded `State` keyframe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardFullState {
    /// Actuator totals.
    pub actuators: Vec<ActuatorTotals>,
    /// Pin bitmap (22 bytes).
    pub pins: Vec<u8>,
    /// Per thermal channel: celsius, heater on.
    pub channels: Vec<(f32, bool)>,
    /// Format 2: PWM channel, duty 0..=1, frequency.
    pub pwm: Option<Vec<(PwmChannel, f32, u32)>>,
}

/// Capture ring fill from a `Pace` report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RingLevel {
    /// Entries in use.
    pub occupancy: u32,
    /// Total entries (from `Hello`).
    pub capacity: u32,
}

/// Firmware evidence for an individual input command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputObservation {
    /// Electrical input pin.
    pub pin: PinIndex,
    /// 0/1 for a forced level, 2 for relinquishing the pin to the board.
    pub level: u8,
    /// False when installed by the return poll, true at its first firmware read.
    pub first_read: bool,
    /// Input command ordinal within the firmware generation.
    pub command_id: u64,
    /// Effective time supplied by the model in the return record.
    pub requested_at: SimTime,
    /// Simulated hardware timer time of the application or first read.
    pub observed_at: SimTime,
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BenchEventKind {
    /// Format 2 `Hello`.
    Hello {
        /// Channel format.
        format: u16,
        /// Generation the firmware was started with.
        generation: u32,
        /// Boot time.
        boot_time: SimTime,
        /// Ring capacity.
        ring_capacity: u32,
        /// Firmware build id.
        build_id: String,
    },
    /// An `R` line.
    DeclarationsReset,
    /// An `A` line.
    ActuatorDeclared(Box<ActuatorDeclaration>),
    /// An `N` line.
    PinDeclared(Box<PinDeclaration>),
    /// A `C` line.
    ThermalChannelDeclared(Box<ThermalChannelDeclaration>),
    /// A `W` line.
    PwmDeclared {
        /// Channel.
        channel: PwmChannel,
        /// Name.
        name: String,
    },
    /// One step of one actuator.
    Step {
        /// Actuator slot.
        actuator: ActuatorId,
        /// Direction sign as sent.
        positive: bool,
    },
    /// A piece of a planned move from a fast board: every actuator of `mask` moves `deltas` steps (one direction
    /// each) between `time` and `time + duration_us`, with the step fraction `s(τ) = a τ + (1 - a) τ²`.
    Move(MovePiece),
    /// A `Diff` record (not used by the model).
    NetSteps {
        /// Net steps per actuator.
        deltas: Vec<(ActuatorId, i64)>,
    },
    /// Pin level change.
    PinLevel {
        /// Pin.
        pin: PinIndex,
        /// Level.
        level: bool,
    },
    /// Duty or frequency change.
    Duty {
        /// Channel.
        channel: PwmChannel,
        /// Duty 0..=1.
        duty: f32,
        /// Frequency in Hz.
        frequency_hz: u32,
    },
    /// Thermal sample.
    Temperature {
        /// Channel.
        channel: ThermalChannelIndex,
        /// Degrees Celsius.
        celsius: f32,
        /// Heater state.
        heater_on: bool,
    },
    /// `M6 T` observed.
    ToolSelected {
        /// Tool number.
        tool: i16,
    },
    /// The firmware read a forced level.
    InputApplied {
        /// Pin.
        pin: PinIndex,
        /// Level.
        level: bool,
    },
    /// The firmware read a release.
    InputReleased {
        /// Pin.
        pin: PinIndex,
    },
    /// Exact timer evidence for an applied override or first read.
    InputObservation(InputObservation),
    /// Pace report.
    PaceReport {
        /// Current limit.
        limit: SimTime,
        /// Held at the limit.
        held: bool,
        /// Ring level (format 2).
        ring: Option<RingLevel>,
    },
    /// Keyframe.
    FullState(Box<BoardFullState>),
    /// Firmware dropped events.
    Dropped {
        /// Count since the previous report.
        count: u32,
    },
    /// A packet was rejected whole.
    PacketRejected {
        /// Why.
        reason: PacketRejectReason,
        /// Packet size.
        bytes: u32,
    },
    /// A kind the model does not use.
    Unexpected {
        /// Record kind.
        kind: u8,
        /// Occurrences in this packet.
        count: u32,
    },
    /// Firmware will start a probe move after its cycle is acknowledged, or has finished the move.
    ProbeCycle {
        /// Electrical input being sampled by the probe move.
        pin: PinIndex,
        /// Nonzero identifier scoped to this firmware generation.
        token: u32,
        /// Commanded feed in µm/s while armed. None means the move ended.
        feed_um_s: Option<u32>,
    },
    /// Firmware has armed an endstop approach or backoff, or ended that motion.
    HomingCycle {
        /// Nonzero motion token scoped to one firmware generation.
        token: u32,
        /// Motion parameters, present until that motion ends.
        motion: Option<HomingMotion>,
    },
    /// Firmware's sampling delay for the matching armed homing move.
    HomingDebounce {
        /// Nonzero motion token scoped to one firmware generation.
        token: u32,
        /// Additional ten-millisecond samples after the first active read.
        polls: u32,
    },
}

/// One piece of a planned move (record kind 17), see [`crate::moves`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MovePiece {
    /// Extruders feeding in the planner block whose delta rounded to zero in this piece.
    /// Only affects segmentation. Older recordings omit these slots.
    #[serde(default)]
    pub continuing_feed: u8,
    /// Piece duration, µs (at least 1).
    pub duration_us: u32,
    /// Shape `a = 2 v0 / (v0 + v1)` in `[0, 2]`: 1 is constant speed, 0 starts from rest, 2 ends at rest.
    pub shape: f32,
    /// Step delta per actuator slot (0 for actuators outside the mask).
    pub deltas: [i32; 6],
}

impl MovePiece {
    /// Fraction of the piece's steps done after the fraction `tau` of its duration.
    #[must_use]
    pub fn fraction(&self, tau: f64) -> f64 {
        let tau = tau.clamp(0.0, 1.0);
        let a = f64::from(self.shape);
        (a * tau + (1.0 - a) * tau * tau).clamp(0.0, 1.0)
    }
}

/// One phase of a firmware homing cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomingMotion {
    /// Firmware axis bitmap, X in bit 0 through C in bit 5.
    pub axes: u8,
    /// Feed in thousandths of the firmware motion units per second, rounded up.
    pub feed_milli_units_s: u32,
    /// The motion backs off from the switch instead of approaching it.
    pub backing_off: bool,
}

impl HomingMotion {
    /// Whether this firmware move named the given machine axis.
    #[must_use]
    pub fn includes_axis(self, axis: char) -> bool {
        "xyzabcuw".find(axis.to_ascii_lowercase()).is_some_and(|index| self.axes & (1 << index) != 0)
    }
}

/// Identity of one decoded event, independent of decoder queue depth and replay batching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPosition {
    /// Source board.
    pub board: BoardSlot,
    /// Source generation.
    pub generation: Generation,
    /// One-based ordinal of the event within the generation.
    pub ordinal: u64,
}

/// Recording metadata identifying the consumed events behind one return write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InputPosition {
    /// Pin, optional edge origin and the held report that authorized delivery.
    Held(u8, Option<EventPosition>, EventPosition),
    /// Pin and optional event that produced the input edge. This is the original two-field row.
    Source(u8, Option<EventPosition>),
}

/// One decoded event with its ordering time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchEvent {
    /// One-based decoder ordinal, or zero for synthetic and previously journaled events.
    #[serde(default)]
    pub ordinal: u64,
    /// Board slot.
    pub board: BoardSlot,
    /// Generation.
    pub generation: Generation,
    /// Ordering time (spec 02 2.8.2).
    pub time: SimTime,
    /// What happened.
    pub kind: BenchEventKind,
}

impl BenchEvent {
    /// Returns the decoder position of a firmware event.
    #[must_use]
    pub fn position(&self) -> Option<EventPosition> {
        (self.ordinal != 0).then_some(EventPosition {
            board: self.board,
            generation: self.generation,
            ordinal: self.ordinal,
        })
    }
}
