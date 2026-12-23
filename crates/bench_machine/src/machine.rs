//! `Machine` (plan 03 steps 3.7 to 3.10): applies the ingest layer's events to the machine state. Steps
//! accumulate per actuator (O(1) per step, pose recomputed every K steps, at time boundaries and before any other
//! event), pins and duties drive the peripheral models through the binding table (`peripherals`), `Temperature`
//! records update heaters, full-state records verify positions (`verify.rs`), and each new firmware generation
//! resets firmware positions while keeping the physical position (`generation.rs`, spec 03 3.2.3). Every pose
//! update advances the peripheral models, evaluates the virtual endstops and the homing tracker, checks travel
//! (`sensors`) and feeds the tool motion segmenter (`motion.rs`). The model never reads the wall clock.
use crate::bindings::PinBindingTable;
use crate::declarations::Declarations;
use crate::motion::OracleBuffers;
use crate::peripherals::{model_for, PeripheralModel};
use crate::power_on::initial_state;
use crate::segmenter::{SegmentationOptions, Segmenter, ToolMotionSegment};
use crate::sensors::inputs::OverridePolarity;
use crate::sensors::SensorTracker;
use crate::solver::common::steps_to_units;
use crate::solver::{build_solver, KinematicsSolver, SolverError};
use crate::state::{InputAuthority, MachineState, PeripheralData, Trust};
use crate::tree::{build_tree, KinematicTree, TreeError, TreePose};
use bench_config::definition::{ActuatorRole, PeripheralDefinition};
use bench_config::{validate, BoardDefinition, DefinitionFinding, FindingSeverity, MachineDefinition};
use bench_ingest::event::{BenchEvent, BenchEventKind, Generation, InputObservation};
use bench_types::warning::{self, Warning, WarningSeverity, PROBE_FALSE_TRIGGER};
use bench_types::{BenchLogger, BoardId, Epoch, LogEvent, PinIndex, SimTime};
use std::sync::Arc;
use thiserror::Error;
mod moves;
mod part;

/// Tunables of the machine model.
#[derive(Debug, Clone, PartialEq)]
pub struct MachineOptions {
    /// Allowed difference between firmware and bench step counts before `machine.kinematics_mismatch` (default
    /// 0: spec 02 2.11 says counts are equal exactly).
    pub tolerance_steps: u32,
    /// Recompute the pose after this many steps (default 32).
    pub pose_every_steps: u32,
    /// Recompute the pose when this much simulated time passed since the last recompute, µs (default 1000).
    pub pose_every_us: u64,
    /// Offset change that counts as a homing event, mm or degrees (default 0.01, spec 03 3.13).
    pub homing_threshold: f64,
    /// Minimum simulated time between two `machine.kinematics_mismatch` warnings of one board, µs (default 1 s).
    pub mismatch_warning_interval_us: u64,
    /// Which level an `InputOverride` carries (default electrical, plan 03 step 3.4 item 4).
    pub polarity: OverridePolarity,
    /// Tool motion segmentation bounds (spec 03 3.10).
    pub segmentation: SegmentationOptions,
    /// Segmentation bounds used once a board sends whole moves (fast boards, plan 31).
    pub whole_move_segmentation: SegmentationOptions,
    /// Maximum simulated duration of a continuous Fast bead between corners or tool changes.
    pub whole_feed_segment_us: u64,
    /// Maximum simulated duration of a Fast milling segment after spindle spin-up.
    pub whole_mill_segment_us: u64,
    /// Largest actuator travel between two pose samples of a whole move, mm or degrees (default 0.5).
    pub move_sense_units: f64,
    /// Longest simulated time between two pose samples of a whole move, µs (default 20 ms).
    pub move_sample_us: u64,
}

impl Default for MachineOptions {
    fn default() -> Self {
        Self {
            tolerance_steps: 0,
            pose_every_steps: 32,
            pose_every_us: 1000,
            homing_threshold: 0.01,
            mismatch_warning_interval_us: 1_000_000,
            polarity: OverridePolarity::default(),
            segmentation: SegmentationOptions::default(),
            whole_move_segmentation: SegmentationOptions::whole_moves(),
            whole_feed_segment_us: 300_000,
            whole_mill_segment_us: 250_000,
            move_sense_units: 0.5,
            move_sample_us: 20_000,
        }
    }
}

/// A level for a bench-driven input, for the owning board's record channel (spec 13.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InputOverride {
    /// Pin the firmware reads.
    pub pin: PinIndex,
    /// Electrical level.
    pub level: bool,
    /// Simulated time the level applies from.
    pub at: SimTime,
}

/// A peripheral whose state changed.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeripheralChange {
    /// Index into `MachineDefinition::peripherals`.
    pub peripheral: usize,
    /// When.
    pub time: SimTime,
    /// New state.
    pub data: PeripheralData,
}

/// What one call produced (valid until the next call).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MachineOutput {
    /// A warning.
    Warning(Warning),
    /// One warning excursion with context from its origin.
    WarningOccurrence(Warning, bench_types::warning::WarningContext),
    /// A peripheral changed.
    PeripheralChanged(PeripheralChange),
    /// An input level to write to a board.
    InputOverride(BoardId, InputOverride),
    /// Leave the pin's electrical level to the firmware.
    InputRelease {
        /// Owning board.
        board: BoardId,
        /// Physical pin.
        pin: PinIndex,
        /// Effective simulated time of the release.
        at: SimTime,
    },
    /// A tool motion segment for the process models (spec 03 3.10).
    Segment(Box<ToolMotionSegment>),
}

/// Why the machine was reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetReason {
    /// The simulated machine was power-cycled.
    PowerCycle,
    /// The definition was reloaded.
    DefinitionReloaded,
    /// The user asked.
    Requested,
}

/// Why a machine could not be built.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum MachineError {
    /// The definition has error findings.
    #[error("the machine definition has {} error finding(s)", .0.len())]
    Invalid(Vec<DefinitionFinding>),
    /// The solver could not be built.
    #[error("kinematics: {0}")]
    Solver(#[from] SolverError),
    /// The tree could not be built.
    #[error("kinematic tree: {0}")]
    Tree(#[from] TreeError),
}

/// The machine model.
pub struct Machine {
    pub(crate) def: Arc<MachineDefinition>,
    pub(crate) solver: Box<dyn KinematicsSolver>,
    pub(crate) tree: KinematicTree,
    pub(crate) state: MachineState,
    pub(crate) bindings: PinBindingTable,
    pub(crate) declarations: Vec<Declarations>,
    pub(crate) default_board: BoardId,
    pub(crate) solver_slot: Vec<Option<usize>>,
    /// Per binding, the actuator position the firmware assumes while its step counter is zero.
    pub(crate) firmware_origin: Vec<f64>,
    pub(crate) axis_output: Vec<Option<usize>>,
    pub(crate) extruder_of: Vec<Option<usize>>,
    pub(crate) inputs_buf: Vec<f64>,
    pub(crate) outputs_buf: Vec<f64>,
    pub(crate) pose: TreePose,
    /// One state model per definition peripheral (same order).
    pub(crate) models: Vec<Box<dyn PeripheralModel>>,
    /// Extruder peripherals served by each peripheral acting as a hot end (indexed by peripheral).
    pub(crate) hotend_extruders: Vec<Vec<usize>>,
    /// Extruder peripheral indices in definition order (the segment's `extruder_mm` order).
    pub(crate) extruders: Vec<usize>,
    pub(crate) oracle: OracleBuffers,
    pub(crate) segmenter: Segmenter,
    pub(crate) sensors: SensorTracker,
    pub(crate) atc: crate::tool_changer::ToolChangerRun,
    pub(crate) input_history: crate::sensors::inputs::InputHistory,
    pub(crate) pose_dirty: bool,
    pub(crate) steps_since_pose: u32,
    pub(crate) last_pose_time: SimTime,
    pub(crate) invalid_warned: bool,
    pub(crate) last_mismatch_warning: Vec<Option<SimTime>>,
    pub(crate) options: MachineOptions,
    pub(crate) logger: Arc<dyn BenchLogger>,
    pub(crate) out: Vec<MachineOutput>,
    pub(crate) pending: Vec<MachineOutput>,
}
