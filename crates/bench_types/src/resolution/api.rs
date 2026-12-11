//! Statistics, commands, jobs and settings of the resolution API (spec 12 section 12.16, spec 06).
use super::{
    CellId, FlowEvent, FlowStatus, PinRequest, PinView, ResolutionMode, ResolutionPolicy,
    ResolutionPolicyPatch, ViewHint,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// One cell and its level (the resolution map and `workpiece_changed.level_changes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CellLevel {
    /// Cell.
    pub cell: CellId,
    /// Level.
    pub level: i8,
}

/// Op-log figures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct OpLogStats {
    /// Ops logged.
    #[ts(type = "number")]
    pub ops: u64,
    /// Resident bytes.
    #[ts(type = "number")]
    pub mem_bytes: u64,
    /// Bytes spilled to disk.
    #[ts(type = "number")]
    pub spilled_bytes: u64,
    /// Ops before this index were dropped (`RES_LOG_TRUNCATED`).
    #[ts(type = "number | null")]
    pub truncated_before: Option<u64>,
}

/// A committed sparse precision window in the workpiece frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PrecisionWindowView {
    /// Effective requested bounds after ray-cap clipping, in the workpiece frame.
    pub bounds_min_mm: [f64; 3],
    /// Effective requested bounds after ray-cap clipping, in the workpiece frame.
    pub bounds_max_mm: [f64; 3],
    /// Finest level present in this window. The transition tiles may be coarser.
    pub level: i8,
    /// Ray pitch at the finest selected level.
    pub pitch_mm: f64,
    /// Allocated capacity across the three ray sets.
    #[ts(type = "number")]
    pub ray_capacity: u64,
    /// Approximate material tile bytes held by the window.
    #[ts(type = "number")]
    pub tile_bytes: u64,
    /// Base tile keys replaced by the sparse overlay, sorted lexicographically.
    pub replaced_tiles: Vec<String>,
    /// Disjoint or overlapping effective interest bounds in the committed overlay.
    #[serde(default)]
    pub regions: Vec<PrecisionRegionView>,
}

/// One precision interest within the shared overlay, in the workpiece frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PrecisionRegionView {
    /// Minimum bounds after stock clipping and shrinking.
    pub bounds_min_mm: [f64; 3],
    /// Maximum bounds after stock clipping and shrinking.
    pub bounds_max_mm: [f64; 3],
    /// Requested level guaranteed in these bounds.
    pub level: i8,
}

/// `GET .../resolution` and the `resolution` topic (spec 12 section 12.16).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ResolutionStats {
    /// Workpiece id.
    pub workpiece_id: String,
    /// The policy in force.
    pub policy: ResolutionPolicy,
    /// Cells per level (`"0"`, `"4"`, ...).
    #[ts(type = "Record<string, number>")]
    pub level_histogram: BTreeMap<String, u64>,
    /// Level of cells not listed in `cells`.
    pub default_level: i8,
    /// Cells whose level differs from `default_level`, sorted.
    pub cells: Vec<CellLevel>,
    /// Cell edge, mm.
    pub cell_edge_mm: f64,
    /// Lattice origin, part frame, mm.
    pub origin_mm: [f64; 3],
    /// Cell counts along X, Y, Z.
    pub cell_counts: [u32; 3],
    /// Tiles, intervals and op log, bytes.
    #[ts(type = "number")]
    pub memory_bytes: u64,
    /// Budget, bytes (0 = unlimited).
    #[ts(type = "number")]
    pub budget_bytes: u64,
    /// The planner could not fit the budget.
    pub over_budget: bool,
    /// Refine jobs queued.
    pub refine_queue: u32,
    /// Refine jobs running.
    pub refine_running: u32,
    /// Age of the oldest queued job, ms.
    #[ts(type = "number")]
    pub refine_oldest_ms: u64,
    /// Refinements applied / discarded / retried since creation.
    #[ts(type = "[number, number, number]")]
    pub refine_counts: [u64; 3],
    /// Active interests by source kind.
    pub interests: BTreeMap<String, u32>,
    /// User pins.
    pub pins: Vec<PinView>,
    /// Op log.
    pub op_log: OpLogStats,
    /// Flow control.
    pub flow: FlowStatus,
    /// The last 20 Throttled and Held periods, oldest first.
    pub flow_history: Vec<FlowEvent>,
    /// Sparse precision window committed at the snapshot workpiece version.
    #[serde(default)]
    pub precision_window: Option<PrecisionWindowView>,
}

/// A workpiece-scoped resolution command (crosses the control socket as JSON text).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResolutionCommand {
    /// A view hint.
    ViewHint {
        /// The hint.
        hint: ViewHint,
    },
    /// Forget a client's view (disconnect).
    DropView {
        /// Client id.
        client_id: String,
    },
    /// Partial policy update.
    SetPolicy {
        /// Changes.
        patch: ResolutionPolicyPatch,
    },
    /// Add a pin.
    Pin {
        /// Pin id chosen by main.
        pin_id: String,
        /// Region and level.
        request: PinRequest,
    },
    /// Remove a pin.
    Unpin {
        /// Pin id.
        pin_id: String,
    },
    /// "Inspect here": a region at a level for a while (`ttl_ms`).
    RequestLevel {
        /// Region.
        request: PinRequest,
        /// Lifetime, ms.
        #[ts(type = "number")]
        ttl_ms: u64,
    },
    /// Rebuild the workpiece at a new full pitch (a job).
    Resample {
        /// Job id chosen by main.
        job_id: String,
        /// New pitch, mm.
        pitch_mm: f64,
    },
    /// Cancel a job.
    CancelJob {
        /// Job id.
        job_id: String,
    },
    /// Flow control: "Resume now".
    ResumeNow,
    /// Flow control: the "Resume automatically" setting.
    SetResumeAutomatically {
        /// On or off.
        on: bool,
    },
    /// Flow control: the pace settings of the server (`pace.*`, spec 06 section 6.19).
    SetFlow {
        /// Changes.
        patch: FlowSettingsPatch,
    },
}

/// Pace settings pushed to a running simulator; every field optional (spec 06 section 6.19).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FlowSettingsPatch {
    /// Nominal grant window, µs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub window_us: Option<u64>,
    /// Probe lockstep window, µs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub probe_window_us: Option<u64>,
    /// Whether a load hold resumes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_auto_resume: Option<bool>,
    /// Simulation lag that starts throttling, µs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub lag_engage_us: Option<u64>,
    /// Simulation lag that ends throttling, µs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub lag_release_us: Option<u64>,
}

/// State of a background job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Waiting or running.
    Running,
    /// Finished.
    Done,
    /// Failed (see `message`).
    Failed,
    /// Cancelled.
    Cancelled,
}

/// A background job (`GET /jobs`, spec 06 section 6.16).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct JobView {
    /// Job id.
    pub job_id: String,
    /// `resample`, `export`.
    pub kind: String,
    /// Session id (empty for a board job).
    pub session_id: String,
    /// Board id of a board job (`sd_image_create`, `sd_image_extract`).
    #[serde(default)]
    pub board_id: Option<String>,
    /// State.
    pub state: JobState,
    /// 0 to 1.
    pub progress: f64,
    /// Detail or error text.
    pub message: String,
}

/// Body of `POST .../resample`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ResampleRequest {
    /// New full pitch, mm.
    pub pitch_mm: f64,
}

/// Server-side resolution and flow defaults (`GET` and `PATCH /settings`, spec 06 section 6.19).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BenchSettings {
    /// Default mode of new workpieces.
    pub default_mode: ResolutionMode,
    /// Default full pitch of new workpieces, mm.
    pub default_pitch_mm: f64,
    /// Quality (`target_pixels_per_cell`).
    pub target_pixels_per_cell: f64,
    /// Memory budget, MB (0 = unlimited).
    pub memory_budget_mb: u32,
    /// Probe pitch, mm.
    pub probe_pitch_mm: f64,
    /// Probe contact tolerance, mm.
    pub probe_contact_tolerance_mm: f64,
    /// Resolution workers (read-only: set in the configuration file; 0 = auto).
    pub resolution_workers: u32,
    /// Flow: resume automatically after a load Held.
    pub resume_automatically: bool,
    /// Flow: nominal window, µs.
    #[ts(type = "number")]
    pub window_nominal_us: u64,
    /// Flow: minimum window, µs.
    #[ts(type = "number")]
    pub window_min_us: u64,
    /// Flow: lag throttle mark, ms.
    pub lag_throttle_ms: u32,
    /// Flow: lag hold mark, ms.
    pub lag_hold_ms: u32,
    /// Flow: lag release mark, ms.
    pub lag_release_ms: u32,
}

impl Default for BenchSettings {
    fn default() -> Self {
        Self {
            default_mode: ResolutionMode::Optimized,
            default_pitch_mm: 0.1,
            target_pixels_per_cell: 1.5,
            memory_budget_mb: 1024,
            probe_pitch_mm: 0.005,
            probe_contact_tolerance_mm: 0.001,
            resolution_workers: 0,
            resume_automatically: true,
            window_nominal_us: 1000,
            window_min_us: 250,
            lag_throttle_ms: 250,
            lag_hold_ms: 500,
            lag_release_ms: 100,
        }
    }
}

impl BenchSettings {
    /// Every problem (field, reason); empty when valid.
    #[must_use]
    pub fn validate(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut bad = |f: &str, m: String| out.push((f.to_owned(), m));
        if !(0.01..=1.0).contains(&self.default_pitch_mm) {
            bad("default_pitch_mm", format!("{} mm is outside 0.01 to 1.0", self.default_pitch_mm));
        }
        if !(0.25..=16.0).contains(&self.target_pixels_per_cell) {
            bad("target_pixels_per_cell", format!("{} is outside 0.25 to 16", self.target_pixels_per_cell));
        }
        if (1..64).contains(&self.memory_budget_mb) {
            bad("memory_budget_mb", "use 0 (unlimited) or at least 64 MB".into());
        }
        if !(self.probe_pitch_mm > 0.0 && self.probe_pitch_mm <= 1.0) {
            bad("probe_pitch_mm", "must be in (0, 1] mm".into());
        }
        if !(self.probe_contact_tolerance_mm > 0.0 && self.probe_contact_tolerance_mm <= 0.1) {
            bad("probe_contact_tolerance_mm", "must be in (0, 0.1] mm".into());
        }
        if self.window_min_us == 0
            || self.window_min_us > self.window_nominal_us
            || self.window_nominal_us > 1_000_000
        {
            bad("window_min_us", "need 0 < window_min_us <= window_nominal_us <= 1 s".into());
        }
        if !(self.lag_release_ms < self.lag_throttle_ms && self.lag_throttle_ms < self.lag_hold_ms) {
            bad("lag_hold_ms", "need lag_release_ms < lag_throttle_ms < lag_hold_ms".into());
        }
        out
    }
}
