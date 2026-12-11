//! Adaptive-resolution contracts (spec 12, plan 12 AR-01): resolution mode and policy, cells and levels,
//! interests, view hints, pins, flow (pacing) state and the statistics of `GET .../resolution`.
//!
//! Types that cross the simulator control socket (postcard) avoid internally tagged enums; the few that need
//! a `kind` tag (`Region`, `ViewCamera`, `ResolutionCommand`) travel as JSON text inside a control command.
mod api;
mod flow;
mod view;

pub use api::*;
pub use flow::*;
pub use view::*;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Rays per cell edge at level 0.
pub const CELL_RAYS_AT_LEVEL_0: u32 = 256;

/// Resolution mode of a workpiece (spec 12 section 12.13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ResolutionMode {
    /// Cell levels follow interest (tool tip, views, pins) within a memory budget.
    #[default]
    Optimized,
    /// Level 0 everywhere.
    Full,
}

impl ResolutionMode {
    /// `optimized` or `full`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Optimized => "optimized",
            Self::Full => "full",
        }
    }

    /// Parses `optimized` or `full`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "optimized" => Some(Self::Optimized),
            "full" => Some(Self::Full),
            _ => None,
        }
    }
}

/// A cubic footprint cell of side `256 * full_pitch`, indexed from the lattice origin (spec 04 4.4). Cells are
/// level independent: the unit of interest, level and refinement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CellId {
    /// Index along X.
    pub x: i32,
    /// Index along Y.
    pub y: i32,
    /// Index along Z.
    pub z: i32,
}

/// Default allocated ray capacity for a probe display window, including all ray sets.
pub const DEFAULT_PRECISION_RAY_LIMIT: u32 = 8_000_000;

fn default_precision_ray_limit() -> u32 {
    DEFAULT_PRECISION_RAY_LIMIT
}

/// The resolution policy (spec 12 section 12.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ResolutionPolicy {
    /// Optimized or Full.
    pub mode: ResolutionMode,
    /// Level-0 pitch, mm.
    pub full_pitch_mm: f64,
    /// Coarsest level.
    pub k_max: i8,
    /// Level of cells nobody looks at.
    pub background_level: i8,
    /// Display quality: screen pixels per ray spacing.
    pub target_pixels_per_cell: f64,
    /// Memory budget, MB (0 = unlimited).
    pub memory_budget_mb: u32,
    /// Level change only when the wanted level differs by more than this.
    pub hysteresis_levels: f64,
    /// A cell keeps a new level at least this long before refining again, ms.
    pub refine_cooldown_ms: u32,
    /// How long a cell must be unwanted before coarsening, ms.
    pub coarsen_delay_ms: u32,
    /// Probe window pitch, mm (Part B).
    pub probe_pitch_mm: f64,
    /// Probe window half size, mm (Part B).
    pub probe_window_half_mm: f64,
    /// Maximum ray capacity of the probe display window across all sets.
    #[serde(default = "default_precision_ray_limit")]
    pub probe_max_window_rays: u32,
}

impl Default for ResolutionPolicy {
    fn default() -> Self {
        Self {
            mode: ResolutionMode::Optimized,
            full_pitch_mm: 0.1,
            k_max: 6,
            background_level: 4,
            target_pixels_per_cell: 1.5,
            memory_budget_mb: 1024,
            hysteresis_levels: 0.6,
            refine_cooldown_ms: 400,
            coarsen_delay_ms: 5000,
            probe_pitch_mm: 0.005,
            probe_window_half_mm: 3.0,
            probe_max_window_rays: DEFAULT_PRECISION_RAY_LIMIT,
        }
    }
}

/// One problem of a policy (`RES_POLICY_*`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PolicyProblem {
    /// Stable code.
    pub code: String,
    /// Field name.
    pub field: String,
    /// Plain-language reason.
    pub message: String,
}

impl ResolutionPolicy {
    /// Every problem of the policy (empty when valid).
    #[must_use]
    pub fn validate(&self) -> Vec<PolicyProblem> {
        let mut out = Vec::new();
        let mut bad = |code: &str, field: &str, message: String| {
            out.push(PolicyProblem { code: code.into(), field: field.into(), message });
        };
        if !(0.01..=1.0).contains(&self.full_pitch_mm) {
            bad(
                "RES_POLICY_PITCH",
                "full_pitch_mm",
                format!("{} mm is outside 0.01 to 1.0", self.full_pitch_mm),
            );
        }
        if !(0..=6).contains(&self.k_max) {
            bad("RES_POLICY_K_MAX", "k_max", format!("{} is outside 0 to 6", self.k_max));
        }
        if self.background_level < 0 || self.background_level > self.k_max {
            bad(
                "RES_POLICY_BACKGROUND",
                "background_level",
                format!("{} must be between 0 and k_max ({})", self.background_level, self.k_max),
            );
        }
        if !(self.target_pixels_per_cell.is_finite() && (0.25..=16.0).contains(&self.target_pixels_per_cell))
        {
            bad(
                "RES_POLICY_QUALITY",
                "target_pixels_per_cell",
                format!("{} is outside 0.25 to 16", self.target_pixels_per_cell),
            );
        }
        if (1..64).contains(&self.memory_budget_mb) {
            bad(
                "RES_POLICY_BUDGET",
                "memory_budget_mb",
                format!("{} MB is too small: use 0 (unlimited) or at least 64 MB", self.memory_budget_mb),
            );
        }
        if !(0.0..=2.0).contains(&self.hysteresis_levels) {
            bad(
                "RES_POLICY_HYSTERESIS",
                "hysteresis_levels",
                format!("{} is outside 0 to 2", self.hysteresis_levels),
            );
        }
        if !(self.probe_pitch_mm > 0.0 && self.probe_pitch_mm <= self.full_pitch_mm) {
            bad(
                "RES_POLICY_PROBE_PITCH",
                "probe_pitch_mm",
                format!("{} mm must be positive and at most the full pitch", self.probe_pitch_mm),
            );
        }
        if !(self.probe_window_half_mm > 0.0 && self.probe_window_half_mm <= 50.0) {
            bad(
                "RES_POLICY_PROBE_WINDOW",
                "probe_window_half_mm",
                format!("{} mm is outside 0 to 50", self.probe_window_half_mm),
            );
        }
        if self.probe_max_window_rays > DEFAULT_PRECISION_RAY_LIMIT {
            bad(
                "RES_POLICY_PROBE_WINDOW",
                "probe_max_window_rays",
                format!("must be at most {DEFAULT_PRECISION_RAY_LIMIT} rays"),
            );
        }
        out
    }

    /// Applies a partial update (unknown fields are absent, so only given fields change).
    pub fn apply(&mut self, patch: &ResolutionPolicyPatch) {
        if let Some(v) = patch.mode {
            self.mode = v;
        }
        if let Some(v) = patch.memory_budget_mb {
            self.memory_budget_mb = v;
        }
        if let Some(v) = patch.target_pixels_per_cell {
            self.target_pixels_per_cell = v;
        }
        if let Some(v) = patch.background_level {
            self.background_level = v;
        }
        if let Some(v) = patch.hysteresis_levels {
            self.hysteresis_levels = v;
        }
        if let Some(v) = patch.refine_cooldown_ms {
            self.refine_cooldown_ms = v;
        }
        if let Some(v) = patch.coarsen_delay_ms {
            self.coarsen_delay_ms = v;
        }
        if let Some(v) = patch.probe_pitch_mm {
            self.probe_pitch_mm = v;
        }
        if let Some(v) = patch.probe_max_window_rays {
            self.probe_max_window_rays = v;
        }
    }
}

/// Body of `PUT .../resolution`: every field optional.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ResolutionPolicyPatch {
    /// New mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mode: Option<ResolutionMode>,
    /// New budget, MB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_budget_mb: Option<u32>,
    /// New quality.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_pixels_per_cell: Option<f64>,
    /// New background level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub background_level: Option<i8>,
    /// New hysteresis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hysteresis_levels: Option<f64>,
    /// New refine cooldown, ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refine_cooldown_ms: Option<u32>,
    /// New coarsen delay, ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub coarsen_delay_ms: Option<u32>,
    /// New probe pitch, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub probe_pitch_mm: Option<f64>,
    /// Limit the allocated probe-window rays, or disable display refinement with zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub probe_max_window_rays: Option<u32>,
}

#[cfg(test)]
mod tests;
