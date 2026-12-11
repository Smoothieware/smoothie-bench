//! Serializable workpiece edit-log records shared by engine and saved-workpiece reader.
use crate::ops::EditOp;
use crate::types::Aabb;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What kind of edit an entry is (plan 12 AR-05 mapping).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoggedOpKind {
    /// Milling, drilling, laser depth.
    SubtractSweep,
    /// Extrusion.
    AddBead,
    /// Box removal.
    SubtractBox,
    /// Box addition (pick and place stamp).
    Stamp,
    /// New content.
    Reset,
    /// Refixture, layer or flood ops (not applied in M3b; logged for completeness).
    Other,
}

#[cfg(feature = "engine")]
impl LoggedOpKind {
    /// The kind of an op.
    #[must_use]
    pub fn of(op: &EditOp) -> Self {
        match op {
            EditOp::Subtract { .. } => Self::SubtractSweep,
            EditOp::Add { .. } => Self::AddBead,
            EditOp::SubtractBox { .. } | EditOp::SubtractBoxes { .. } => Self::SubtractBox,
            EditOp::AddBox { .. } => Self::Stamp,
            EditOp::Reset { .. } => Self::Reset,
            EditOp::Refixture { .. } | EditOp::LayerOp { .. } | EditOp::DeleteConnectedBody { .. } => {
                Self::Other
            }
        }
    }
}

/// One logged op.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoggedOp {
    /// Index in the log.
    pub index: u64,
    /// Simulated time of the edit, µs.
    pub sim_time_us: u64,
    /// Kind.
    pub kind: LoggedOpKind,
    /// Box the op can reach (`None` for ops that reach everything, such as resets).
    pub bbox: Option<Aabb>,
    /// The op.
    pub op: Arc<EditOp>,
}
