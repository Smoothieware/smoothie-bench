//! Adaptive resolution (spec 12, plan 12 Part A): cell and level geometry, the op log, the per-cell op index,
//! interests, the screen-space level of a view, memory estimates and the planner that decides cell levels.
pub mod budget;
pub mod geometry;
pub mod interest;
pub(crate) mod logged_op;
#[cfg(feature = "engine")]
pub mod op_log;
mod par;
pub mod planner;
pub mod precision;
#[cfg(feature = "engine")]
pub mod tile_index;
pub mod view;
