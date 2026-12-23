//! Read-only inspection of the stock and of executed motion (plan improve-6): sections, starting-stock
//! classification and the part-relative motion trace. Every coordinate is in the part frame, mm; operation
//! indices are decimal strings because they can exceed the browser's exact integer range.
use crate::api::ToolPathState;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Most points in one classification request (4096 triangles, two samples each).
pub const MAX_CLASSIFY_POINTS: usize = 8192;
/// Most records in one trace page.
pub const MAX_TRACE_PAGE: u16 = 4096;

/// One measured section of the stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct InspectionSection {
    /// Workpiece id.
    pub piece_id: String,
    /// Simulator generation that answered.
    pub generation: u32,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Workpiece version when the section was taken.
    #[ts(type = "number")]
    pub version: u64,
    /// `x`, `y` or `z`: the plane normal.
    pub axis: String,
    /// `current` or `baseline`.
    pub source: String,
    /// `preview` or `settled`.
    pub quality: String,
    /// Every sample was evaluated at full resolution at its ray.
    pub exact: bool,
    /// The coordinate actually sampled along the normal (may sit just inside the upper bound).
    pub coordinate_mm: f64,
    /// Index of the reset whose shape is the starting stock.
    pub reset_op: String,
    /// Inclusive index of the newest operation shown.
    pub cutoff_op: String,
    /// Unit vector along the columns.
    pub u_axis: [f64; 3],
    /// Unit vector along the rows.
    pub v_axis: [f64; 3],
    /// Centre of sample (0, 0).
    pub first_center_mm: [f64; 3],
    /// Step to the next column.
    pub step_u_mm: [f64; 3],
    /// Step to the next row.
    pub step_v_mm: [f64; 3],
    /// Distance between neighbouring samples, mm.
    pub spacing_mm: f64,
    /// Lattice rays between neighbouring samples.
    pub stride: u32,
    /// Samples per row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Row-major material ids (zero is air), base64; exactly `width * height` bytes once decoded.
    pub material_ids_b64: String,
    /// No sample holds material.
    pub empty: bool,
    /// Lower corner of the stock bounds in the part frame (the cap is clamped to it).
    pub bounds_min_mm: [f64; 3],
    /// Upper corner of the stock bounds in the part frame.
    pub bounds_max_mm: [f64; 3],
}

/// Identity and counts carried in the metadata of an `SBIB` starting-stock body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct InspectionBaselineMeta {
    /// Workpiece id.
    pub piece_id: String,
    /// Simulator generation that answered.
    pub generation: u32,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Workpiece version when the shape was taken.
    #[ts(type = "number")]
    pub version: u64,
    /// Index of the reset this shape belongs to.
    pub reset_op: String,
    /// Level of the temporary lattice used.
    pub level: i8,
    /// Ray spacing of that lattice, mm.
    pub spacing_mm: f64,
    /// Vertices in the body.
    pub vertex_count: u32,
    /// Indices in the body (a multiple of three).
    pub index_count: u32,
    /// Always `part`.
    pub frame: String,
    /// The starting stock holds no material (a deliberately empty reset).
    pub empty: bool,
}

/// Points whose starting-stock and current material the change tint compares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct InspectionClassifyRequest {
    /// The workpiece epoch the caller displays.
    pub epoch: u32,
    /// Starting-stock reset of the displayed section or mesh.
    pub reset_op: String,
    /// Inclusive newest operation of the displayed geometry.
    pub cutoff_op: String,
    /// Caller's request serial, echoed.
    #[ts(type = "number")]
    pub serial: u64,
    /// Caller's tile revision, echoed.
    #[ts(type = "number")]
    pub revision: u64,
    /// Part-frame points, at most 8192.
    pub points: Vec<[f64; 3]>,
}

/// Starting-stock and current material per requested point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct InspectionClassification {
    /// Workpiece id.
    pub piece_id: String,
    /// Simulator generation that answered.
    pub generation: u32,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Echoed serial.
    #[ts(type = "number")]
    pub serial: u64,
    /// Echoed revision.
    #[ts(type = "number")]
    pub revision: u64,
    /// `[starting stock, current]` material per point; zero is air.
    pub classes: Vec<[u8; 2]>,
}

/// One executed motion segment, in the part frame. Records are never joined to their neighbours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PartTraceRecord {
    /// Monotonic within a trace epoch.
    #[ts(type = "number")]
    pub sequence: u64,
    /// Segment id from the segmenter.
    #[ts(type = "number")]
    pub segment_id: u64,
    /// Start, simulated µs (inclusive).
    #[ts(type = "number")]
    pub t0_us: u64,
    /// End, simulated µs (inclusive).
    #[ts(type = "number")]
    pub t1_us: u64,
    /// Tool tip at the start.
    pub from_mm: [f64; 3],
    /// Tool tip at the end.
    pub to_mm: [f64; 3],
    /// Commanded process state (never proof that material was removed).
    pub category: ToolPathState,
    /// The segment was a dwell.
    pub dwell: bool,
}

/// A page of the part-relative motion trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PartTracePage {
    /// Simulator generation that answered.
    pub generation: u32,
    /// Trace epoch; a new part, a reset or time running backwards starts a new one.
    #[ts(type = "number")]
    pub trace_epoch: u64,
    /// Oldest sequence still held (equal to `next_sequence` when empty).
    #[ts(type = "number")]
    pub oldest_sequence: u64,
    /// Sequence the next recorded segment will get.
    #[ts(type = "number")]
    pub next_sequence: u64,
    /// Records the caller asked for are missing: they expired or predate a restored checkpoint.
    pub gap: bool,
    /// `expired` or `restored` when part of the history is unavailable.
    pub partial_reason: Option<String>,
    /// Records in ascending sequence order.
    pub records: Vec<PartTraceRecord>,
    /// Simulated time from the first segment of this epoch to the newest, dwells included, µs.
    #[ts(type = "number")]
    pub elapsed_us: u64,
    /// Part-relative tool tip travel of every segment of this epoch, expired ones included, mm.
    pub total_tip_mm: f64,
}
