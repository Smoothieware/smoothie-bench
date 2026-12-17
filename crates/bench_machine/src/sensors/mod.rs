//! Bench-driven inputs, virtual endstops, homing detection and travel checks (plan 03 step 3.10, spec 03
//! sections 3.7.1, 3.12 and 3.13). The machine model owns every bench-driven input and is its only writer: it
//! emits `MachineOutput::InputOverride` for the owning board's record channel.
pub mod endstop;
pub mod homing;
pub mod inputs;
mod probe;
pub mod travel;

use bench_types::SimTime;
use homing::{ActiveHoming, HomingTracker};

/// Runtime bookkeeping of the sensors (not part of `MachineState`: it only serves change detection).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SensorTracker {
    /// Endstop basis values at the last evaluation, per definition endstop (`None` before the first one).
    pub(crate) endstop_values: Vec<Option<f64>>,
    /// Physical overshoot allowed by the announced homing feed and firmware debounce.
    pub(crate) endstop_reaction: Vec<f64>,
    /// Board and token of the announced move whose switches are currently being approached.
    pub(crate) active_homing: Option<ActiveHoming>,
    /// Discarded travel while pressing a stop, by binding.
    pub(crate) pressed: Vec<f64>,
    pub(crate) impact_reported: Vec<bool>,
    /// Time of the last evaluation.
    pub(crate) evaluated_at: SimTime,
    /// Axis values at the last evaluation, per definition axis.
    pub(crate) axis_values: Vec<f64>,
    /// An out-of-travel excursion is in progress, per axis.
    pub(crate) out_of_travel: Vec<bool>,
    /// `machine.unhomed_motion` was emitted for the axis since it was last homed.
    pub(crate) unhomed_warned: Vec<bool>,
    /// Homing state per axis.
    pub(crate) homing: HomingTracker,
}

impl SensorTracker {
    pub(crate) fn new(endstops: usize, axes: usize) -> Self {
        Self {
            endstop_values: vec![None; endstops],
            endstop_reaction: vec![travel::ENDSTOP_REACTION_ALLOWANCE; endstops],
            active_homing: None,
            pressed: Vec::new(),
            impact_reported: Vec::new(),
            evaluated_at: SimTime::ZERO,
            axis_values: vec![0.0; axes],
            out_of_travel: vec![false; axes],
            unhomed_warned: vec![false; axes],
            homing: HomingTracker::new(axes),
        }
    }
}
