//! Wear and use of what a machine consumes (plan 05 PR-18). Cutter wear lasts as long as the process; pen and laser
//! counts restart with each workpiece.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One consumable's use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ConsumableView {
    /// Tool id or peripheral id.
    pub id: String,
    /// `cutter`, `pen` or `laser_tube`.
    pub kind: String,
    /// Amount used, in `unit`.
    pub used: f64,
    /// Amount at which it is spent, in `unit`; `None` when no life is declared.
    pub limit: Option<f64>,
    /// `mm3` (aluminium-equivalent volume cut), `mm2` (inked area) or `h` (beam on).
    pub unit: String,
}
