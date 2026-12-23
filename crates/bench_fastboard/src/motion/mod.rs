//! Motion: arm solutions, line and arc segmentation, the Smoothie planner and the move executor (plan 31).
//!
//! This is the part of the fast board that replaces `Robot::append_*`, `Planner`, `Conveyor` and `StepTicker` of
//! SmoothieV2. Positions handed in are **machine coordinates** (MCS, mm for X Y Z, raw units for axes 3..),
//! already offset by the robot layer (WCS, G92, tool offset). Rates are mm/s. Every motion is reported as
//! [`MovePiece`]s: whole-move pieces of constant acceleration that never cross a block or trapezoid phase
//! boundary, never end after the time the caller allows, and never last longer than [`MAX_PIECE_US`].
//!
//! Timing follows the firmware: blocks are queued (capacity [`QUEUE_CAPACITY`]) and only start when the queue has
//! been non-empty for [`QUEUE_DELAY_US`], when it is full, or when the caller forces it ([`Motion::force_start`],
//! used by every `wait_for_idle`). A block that started is never re-planned.
//!
//! The module is synchronous and deterministic: it has no clock of its own; the engine passes simulated time.

pub use bench_wire::event::MovePiece;

/// Number of actuator slots a [`MovePiece`] can carry (alpha..zeta).
pub const MAX_ACTUATORS: usize = 6;
/// Committed planner blocks (`planner_queue_size` 32 minus one).
pub const QUEUE_CAPACITY: usize = 31;
/// `queue_delay_time_ms` (100 ms).
pub const QUEUE_DELAY_US: u64 = 100_000;
/// Longest piece, µs (keeps sensor sampling of a long move fine enough on the simulator side).
pub const MAX_PIECE_US: u64 = 20_000;

/// Opaque caller tag carried by every block a call produced (the engine uses it for `$J` completion and laser
/// power).
pub type MoveTag = u64;

/// What the executor produced while advancing time.
#[derive(Debug, Clone, PartialEq)]
pub enum MotionOutput {
    /// One piece; `start_us + piece.duration_us` is at most the `until` given to [`Motion::advance`].
    Piece {
        /// Start of the piece, simulated µs.
        start_us: u64,
        /// The motion.
        piece: MovePiece,
        /// Tag of the block it belongs to.
        tag: MoveTag,
        /// Block speed at the start and end of the piece divided by the block's nominal speed (0..1): laser
        /// proportional power.
        speed_ratio: (f32, f32),
    },
    /// A block started executing at this time.
    BlockStarted {
        /// Simulated µs.
        at_us: u64,
        /// Its tag.
        tag: MoveTag,
    },
    /// A block finished executing (its queue slot is free) at this time.
    BlockFinished {
        /// Simulated µs.
        at_us: u64,
        /// Its tag.
        tag: MoveTag,
    },
}

mod api;
mod compensation;
mod config;
mod executor;
mod hold;
mod kinematics;
mod planner;
mod robot;
mod state;
#[cfg(test)]
mod tests;
mod ticks;

pub use api::*;
pub use compensation::{CartGrid, Compensation};
