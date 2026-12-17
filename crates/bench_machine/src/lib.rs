//! Machine model (plan 03): kinematics solvers (Stage A: actuators to axes), the kinematic tree (Stage B: joints
//! to link poses), the runtime [`MachineState`] and [`Machine`], which applies the ingest layer's events to it:
//! peripheral models, virtual endstops and homing detection, and the tool motion segments for the process.
//!
//! The model is deterministic: it never reads the wall clock, and the same events give the same state.
pub mod baseline;
mod checkpoint;
mod collision;
pub mod declarations;
mod generation;
pub mod machine;
mod motion;
pub mod peripherals;
pub mod pnp;
pub mod power_on;
pub mod segmenter;
pub mod sensors;
mod sleeve;
pub mod solver;
pub mod state;
pub mod tool_changer;
pub mod tree;
mod verify;

pub use peripherals::binding as bindings;

pub use baseline::Baseline;
pub use declarations::{DeclarationChange, Declarations};
pub use machine::{
    InputOverride, Machine, MachineError, MachineOptions, MachineOutput, PeripheralChange, ResetReason,
};
pub use segmenter::{SegmentKind, SegmentationOptions, Segmenter, ToolMotionSegment};
pub use sensors::inputs::{override_level, override_level_for, OverridePolarity};
pub use sensors::travel::ENDSTOP_REACTION_ALLOWANCE;
pub use solver::{build_solver, KinematicsSolver, SolverDescription, SolverError, SolverKind, SolverLayout};
pub use state::{MachineState, PeripheralData, SnapshotOutcome, Trust};
pub use tree::{build_tree, KinematicTree, TreeError, TreePose};
