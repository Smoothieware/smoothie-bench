//! `Snapshot` (spec 01 section 1.9.1) and the control commands of a machine session (section 1.9.2).
//!
//! The types cross two boundaries: postcard over the simulator control socket and JSON over the API. Postcard
//! needs plain structs and externally tagged enums, so nothing here uses `#[serde(tag)]`, `untagged` or
//! `skip_serializing_if`. `u64` fields are exported to TypeScript as `number` (spec 06 section 6.2).
use crate::warning::SessionWarning;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
mod part;
pub use part::{CommandError, ControlCommand};

/// State of a machine session (spec 01 section 1.9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// Simulator spawned, `Configure` not yet applied.
    Starting,
    /// No board attached, or a board's `Hello` and declarations are not complete.
    WaitingForBoard,
    /// Records flowing, grants issued.
    Running,
    /// Grants withheld (user pause).
    Held,
    /// A board started a new generation; the machine position follows from its next full state.
    BoardRestarting,
    /// Replaying a crash journal.
    Recovering,
    /// The definition failed validation or the simulator gave up.
    Failed,
    /// Replay reached its end.
    Finished,
}

impl SessionState {
    /// The `snake_case` name used in logs and the API.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::WaitingForBoard => "waiting_for_board",
            Self::Running => "running",
            Self::Held => "held",
            Self::BoardRestarting => "board_restarting",
            Self::Recovering => "recovering",
            Self::Failed => "failed",
            Self::Finished => "finished",
        }
    }
}

/// Where a board is in its generation handshake (plan 03 step 3.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum BoardPhase {
    /// Attached; waiting for the firmware's `Hello`.
    AwaitingHello,
    /// `Hello` seen; declarations still arriving, records buffered.
    Declaring,
    /// Declarations complete, initial overrides written, grants allowed.
    Running,
}

/// A motor the running firmware declared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DeclaredMotorView {
    /// Actuator index, 0 to 5.
    pub actuator: u8,
    /// Steps per mm (per degree when rotary) in effect.
    pub steps_per_mm: f64,
}

/// What the running firmware of a board declared.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardDeclarationsView {
    /// Motors, by index.
    pub actuators: Vec<DeclaredMotorView>,
    /// Names of the pins in use, sorted.
    pub pins: Vec<String>,
}

/// One board of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardSessionView {
    /// `board0` .. `board255`.
    pub board_id: String,
    /// Record generation being read (`None` before the first record).
    pub generation: Option<u32>,
    /// Handshake phase.
    pub phase: BoardPhase,
    /// Latest simulated time seen, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Limit of the last grant sent, µs.
    #[ts(type = "number")]
    pub granted_us: u64,
    /// Records applied so far.
    #[ts(type = "number")]
    pub records: u64,
    /// Records waiting for the declarations to complete.
    #[ts(type = "number")]
    pub buffered: u64,
    /// Records lost (firmware `Dropped` plus pre-declaration buffer overflow).
    #[ts(type = "number")]
    pub dropped: u64,
    /// True when part of the stream is uncertain (drops, rejected packets, buffer overflow).
    pub uncertain: bool,
    /// What the firmware declared in this generation; empty before it has.
    pub declared: BoardDeclarationsView,
}

/// Session part of a snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Flat wire contract: each flag is an independent API field.
pub struct SessionSummary {
    /// Revision actually loaded by the simulator, when it came from the library.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub machine_revision: Option<u64>,
    /// Session state.
    pub state: SessionState,
    /// True while the user paused grants.
    pub is_paused: bool,
    /// Playback speed (live sessions are capped at 1).
    pub playback_speed: f64,
    /// Replay has no wall-clock speed limit.
    #[serde(default)]
    pub is_unpaced: bool,
    /// Why grants are withheld (`user_pause`, `waiting_for_declarations`, `definition_invalid`).
    pub hold_causes: Vec<String>,
    /// True after a board restart under the `ask` policy until the user keeps or resets the workpiece.
    #[serde(default)]
    pub is_answer_required: bool,
    /// Boards of the machine.
    pub boards: Vec<BoardSessionView>,
    /// Whether a paused step can start at the current position.
    pub can_step: bool,
    /// Whether a replay is loaded and the session can seek in it.
    pub can_seek: bool,
    /// Current live time or the end of the loaded recording.
    #[ts(type = "number")]
    pub max_sim_time_us: u64,
    /// Measured simulation progress per wall second.
    pub wall_to_sim_ratio: f64,
}

/// One axis of the machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct AxisView {
    /// Axis letter.
    pub axis_id: String,
    /// Physical position, mm or degrees.
    pub position: f64,
    /// Position in the firmware's frame (physical minus the homing offset).
    pub firmware_position: f64,
    /// True once homed.
    pub homed: bool,
    /// Lower travel limit.
    pub min: f64,
    /// Upper travel limit.
    pub max: f64,
}

/// One actuator (stepper channel) of a board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ActuatorView {
    /// Owning board.
    pub board_id: String,
    /// Firmware actuator index.
    pub actuator: u8,
    /// Net step count.
    #[ts(type = "number")]
    pub steps: i64,
    /// Position in actuator units.
    pub position: f64,
    /// Steps taken forward.
    #[ts(type = "number")]
    pub forward_total: u64,
    /// Steps taken backward.
    #[ts(type = "number")]
    pub backward_total: u64,
}

/// An endstop or probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SensorView {
    /// Endstop or probe id from the definition.
    pub id: String,
    /// True while triggered.
    pub triggered: bool,
}

/// A bench-driven input of the firmware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct InputView {
    /// Input id from the definition.
    pub input_id: String,
    /// Owning board.
    pub board_id: String,
    /// Declared pin index (`None` while unbound).
    pub pin: Option<u8>,
    /// Logical state.
    pub active: bool,
    /// Electrical level written.
    pub level: bool,
    /// Level the firmware last confirmed reading.
    pub firmware_read: Option<bool>,
}

/// A peripheral, flattened to a few display fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PeripheralView {
    /// Peripheral id from the definition.
    pub peripheral_id: String,
    /// `spindle`, `extruder`, `heater`, `fan`, `laser`, `relay`, `tool_changer`, `gripper`, `servo`, `feeder`,
    /// `sensor`.
    pub kind: String,
    /// On, firing, open or active, depending on the kind.
    pub is_on: bool,
    /// Main value: rpm, filament fed mm, °C, duty, W, angle, advances.
    pub value: f64,
    /// Human-readable details (`rpm_target=12000 cutting_ready=true`).
    pub detail: String,
    /// Structured spindle state; null for anything else, absent in recordings made before it existed.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub spindle: Option<SpindleView>,
    /// Heater readings with independent validity for temperature and target.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub heater: Option<HeaterView>,
}

/// Missing measurements are distinct from a real reading of zero degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct HeaterView {
    /// Last measured temperature in degrees Celsius, once reported.
    pub actual_c: Option<f32>,
    /// Requested setpoint in degrees Celsius, when reported.
    pub target_c: Option<f32>,
}

/// The commanded side of a spindle. `PeripheralView::value` stays the actual speed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SpindleView {
    /// Commanded speed, rpm; zero when stopped.
    pub target_rpm: f64,
    /// Commanded direction.
    pub clockwise: bool,
    /// True once the actual speed allows cutting.
    pub cutting_ready: bool,
}

/// A single physical owner for each identified rack assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum AssemblyOwner {
    /// Supported by the home pocket.
    Pocket,
    /// Retained in the spindle.
    Spindle,
    /// Released without support. Coordinates are the release point in machine mm.
    Dropped([f64; 3]),
}

/// A fitted tool in a fixed-pocket rack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolAssemblyView {
    /// Stable assembly identity.
    pub assembly_id: String,
    /// Workshop purchase, absent on standalone machines.
    pub workshop_item_id: Option<String>,
    /// Library cutter or probe model.
    pub tool_id: String,
    /// Stable home pocket.
    pub slot_id: String,
    /// Changer that owns the home pocket.
    pub changer_id: String,
    /// Spindle served by this changer.
    pub spindle_id: String,
    /// Current mechanical support.
    pub owner: AssemblyOwner,
}

/// Tool pose summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolView {
    /// Tool tip in machine coordinates, mm.
    pub tip_mm: [f64; 3],
    /// Tool tip in part coordinates (the frame workpieces are placed in), mm.
    #[serde(default)]
    pub tip_part_mm: [f64; 3],
    /// `tip_part_mm` as the machine stood at power-on, mm.
    #[serde(default)]
    pub rest_tip_part_mm: [f64; 3],
    /// Tool axis direction in part coordinates (unit vector).
    pub axis: [f64; 3],
    /// Active tool from the definition.
    pub active_tool: Option<String>,
    /// Tool number the firmware selected.
    pub selected_tool_number: Option<i16>,
    /// One-based pocket that supplied the spindle, independent of the requested tool.
    #[serde(default)]
    pub loaded_slot: Option<u16>,
    /// Physical inventory for identified rack fittings.
    #[serde(default)]
    pub assemblies: Vec<ToolAssemblyView>,
}

/// Last comparison of the model with a firmware full-state record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FullStateCheckView {
    /// Simulated time of the record, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Board that sent it.
    pub board_id: String,
    /// Largest axis difference, mm or degrees.
    pub max_axis_error: f64,
    /// Positions agree within tolerance.
    pub positions_match: bool,
    /// Step totals agree.
    pub totals_match: bool,
    /// `matched`, `position_jump` or `adopted`.
    pub outcome: String,
}

/// One extruder's consumables and readings (spec 06 section 6.9 `extruders`, plan 07 consumables panel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ExtruderView {
    /// Extruder peripheral id.
    pub id: String,
    /// Spool material name.
    pub material: String,
    /// Filament left on the spool, mm.
    pub filament_remaining_mm: f64,
    /// Spool length when full, mm.
    pub filament_initial_mm: f64,
    /// Filament left, g.
    pub filament_remaining_g: f64,
    /// The runout point is reached.
    pub runout: bool,
    /// Filament pushed forward since the workpiece was created, mm.
    pub filament_used_mm: f64,
    /// Volume the workpiece reported added, mm³.
    pub deposited_mm3: f64,
    /// Volume the flow asked for, mm³.
    pub commanded_mm3: f64,
    /// Beads deposited.
    #[ts(type = "number")]
    pub beads: u64,
    /// Last layer height used, mm (0 before the first bead).
    pub layer_height_mm: f64,
    /// Hot-end temperature last reported by the firmware, °C.
    pub hotend_c: Option<f32>,
    /// Bed temperature last reported by the firmware, °C.
    pub bed_c: Option<f32>,
}

/// Parts left in a feeder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FeederView {
    /// Feeder peripheral id.
    pub feeder_id: String,
    /// Parts left.
    pub remaining: u32,
}

/// A released part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PlacedPartView {
    /// Feeder it came from.
    pub feeder_id: String,
    /// Nozzle tip at release, machine frame, mm.
    pub position_mm: [f64; 3],
}

/// Pick and place parts of a snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PartsView {
    /// Feeders.
    pub feeders: Vec<FeederView>,
    /// Grippers holding a part.
    pub holding: Vec<String>,
    /// The latest released parts, oldest first.
    pub placed: Vec<PlacedPartView>,
    /// All parts released since power on.
    #[ts(type = "number")]
    pub placed_total: u64,
}

/// Machine part of a snapshot (spec 03 section 3.9 summarised).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineStateView {
    /// Simulated time of the latest frame impact, microseconds.
    #[ts(type = "number | null")]
    pub frame_impact_us: Option<u64>,
    /// Struck joint in tree order.
    pub impact_joint: Option<usize>,
    /// Direction in joint coordinates.
    pub impact_positive: bool,
    /// True for a servo following error.
    pub impact_servo: bool,
    /// Machine time, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// State epoch (changes on reset).
    pub epoch: u32,
    /// Axes in definition order.
    pub axes: Vec<AxisView>,
    /// Actuators.
    pub actuators: Vec<ActuatorView>,
    /// Joint values in tree order.
    pub joint_values: Vec<f64>,
    /// Tool pose.
    pub tool: ToolView,
    /// False when the kinematics could not place the tool.
    pub pose_valid: bool,
    /// Endstops.
    pub endstops: Vec<SensorView>,
    /// Probes.
    pub probes: Vec<SensorView>,
    /// Bench-driven inputs.
    pub inputs: Vec<InputView>,
    /// Peripherals.
    pub peripherals: Vec<PeripheralView>,
    /// Pick and place parts (empty on machines without feeders and grippers).
    #[serde(default)]
    pub parts: PartsView,
    /// Last full-state check.
    pub last_check: Option<FullStateCheckView>,
}

/// Counters of the simulation thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SnapshotCounters {
    /// Events applied to the machine.
    #[ts(type = "number")]
    pub events: u64,
    /// Event batches received.
    #[ts(type = "number")]
    pub batches: u64,
    /// Records lost.
    #[ts(type = "number")]
    pub dropped: u64,
    /// Grants sent.
    #[ts(type = "number")]
    pub grants: u64,
    /// Input overrides written.
    #[ts(type = "number")]
    pub overrides: u64,
    /// Tool motion segments produced.
    #[ts(type = "number")]
    pub segments: u64,
    /// Warnings raised (before deduplication).
    #[ts(type = "number")]
    pub warnings: u64,
}

/// An active recording of the session's record streams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecordingStatus {
    /// Recording id (the file name without `.sbrec`).
    pub name: String,
    /// File bytes written.
    #[ts(type = "number")]
    pub bytes: u64,
    /// Firmware records written.
    #[ts(type = "number")]
    pub records: u64,
    /// Simulated time at the start, µs.
    #[ts(type = "number")]
    pub started_sim_time_us: u64,
    /// Entries were dropped because the disk was too slow.
    pub is_lossy: bool,
    /// Writing failed; the file ends where it failed.
    pub is_failed: bool,
}

/// What a simulator publishes to the main process (spec 01 section 1.9.1), with the workpiece summary (M3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Snapshot {
    /// The recording being written, if any.
    #[serde(default)]
    pub recording: Option<RecordingStatus>,
    /// Strictly increasing per simulator generation.
    #[ts(type = "number")]
    pub snapshot_id: u64,
    /// Simulator generation.
    pub generation: u32,
    /// Machine id.
    pub machine_id: String,
    /// Simulated time of the machine's first board, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Wall clock, milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub wall_time_ms: u64,
    /// Session summary.
    pub session: SessionSummary,
    /// Machine state (`None` while no valid definition is loaded).
    pub machine: Option<MachineStateView>,
    /// Counters.
    pub counters: SnapshotCounters,
    /// Active warnings, deduplicated by code and subject, at most 200.
    pub warnings: Vec<SessionWarning>,
    /// Exclusive upper bound of the warning occurrence journal.
    #[serde(default)]
    #[ts(type = "number")]
    pub warning_history_cursor: u64,
    /// The session's workpiece (`None` before one is created).
    pub workpiece: Option<crate::workpiece::WorkpieceSummary>,
    /// Flow control (pacing) state (spec 12 section 12.11).
    #[serde(default)]
    pub flow: crate::resolution::FlowStatus,
    /// Resolution statistics of the workpiece (spec 12 section 12.16; `None` without a workpiece).
    #[serde(default)]
    pub resolution: Option<crate::resolution::ResolutionStats>,
    /// Extruders of the machine, in definition order (empty without one).
    #[serde(default)]
    pub extruders: Vec<ExtruderView>,
    /// Cutters, pens and laser tubes used.
    #[serde(default)]
    pub consumables: Vec<crate::consumable::ConsumableView>,
    /// Electrical pin levels published for the inputs topic.
    #[serde(default)]
    pub driven_inputs: Vec<crate::api::DrivenInput>,
    /// Input history epoch within this simulator generation.
    #[serde(default)]
    #[ts(type = "number")]
    pub input_history_epoch: u64,
    /// Revision of the latest input state change within the epoch.
    #[serde(default)]
    #[ts(type = "number")]
    pub input_revision: u64,
    /// Exclusive upper bound of the probe result indices.
    #[serde(default)]
    #[ts(type = "number")]
    pub probe_result_cursor: u64,
    /// Most recent revision of the firmware evidence on a probe result.
    #[serde(default)]
    #[ts(type = "number")]
    pub probe_evidence_revision: u64,
}

/// Lowest playback speed (spec 06 section 6.10.2).
pub const MIN_PLAYBACK_SPEED: f64 = 0.1;
/// Highest playback speed of a replay.
pub const MAX_PLAYBACK_SPEED: f64 = 100.0;
/// Highest playback speed of a live session (decision 0.12.1).
pub const MAX_LIVE_PLAYBACK_SPEED: f64 = 1.0;
