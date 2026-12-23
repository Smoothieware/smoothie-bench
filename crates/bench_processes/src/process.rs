//! The `Process` trait (spec 05 5.2): a process turns tool motion segments into workpiece edits and warnings,
//! then analyses the edit reports the simulation thread hands back after applying its edits.
use crate::fdm::spool::FilamentRemaining;
use bench_machine::ToolMotionSegment;
use bench_types::{SimTime, ToolId, Warning};
use bench_workpiece::ops::{EditOp, EditReport, StampSweep};
use glam::DVec3;

/// Read-only workpiece questions a process may ask while deciding (spec 05 5.2 rule 2: it sees the workpiece as
/// it stood before the edits of the current segment).
pub trait WorkpieceQuery {
    /// Whether the body swept along `sweep` (flutes only when `cutting_only`) touches material.
    fn sweep_overlaps(&self, sweep: &StampSweep, cutting_only: bool) -> bool;
    /// Full pitch, mm.
    fn pitch_mm(&self) -> f64;
    /// The top (part frame Z) of the highest material under `(x, y)` whose bottom is below `z`, exact at level 0.
    fn surface_below(&self, x: f64, y: f64, z: f64) -> Option<f64>;
    /// The bottom of the workpiece lattice, part frame Z.
    fn bottom_z(&self) -> f64;
    /// Lower and upper corner of the workpiece lattice, part frame; `None` without a workpiece.
    fn bounds(&self) -> Option<(DVec3, DVec3)>;
    /// The only material the workpiece can hold, when there is just one.
    fn sole_material(&self) -> Option<u8> {
        None
    }
    /// The material at a point (0 is air), `None` outside the workpiece.
    fn material_at(&self, point: DVec3) -> Option<u8>;
    /// The laser dose layer, when the workpiece keeps one.
    fn dose_layer(&self) -> Option<&bench_workpiece::layers::DoseLayer> {
        None
    }
}

impl WorkpieceQuery for bench_workpiece::TriDexelWorkpiece {
    fn sweep_overlaps(&self, sweep: &StampSweep, cutting_only: bool) -> bool {
        bench_workpiece::TriDexelWorkpiece::sweep_overlaps(self, sweep, cutting_only).unwrap_or(false)
    }

    fn pitch_mm(&self) -> f64 {
        self.config().full_pitch_mm
    }

    fn surface_below(&self, x: f64, y: f64, z: f64) -> Option<f64> {
        bench_workpiece::TriDexelWorkpiece::surface_below(self, x, y, z).ok().flatten()
    }

    fn bottom_z(&self) -> f64 {
        bench_workpiece::TriDexelWorkpiece::bottom_z(self)
    }

    fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let config = self.config();
        Some((config.bounds_min, config.bounds_max))
    }

    fn sole_material(&self) -> Option<u8> {
        bench_workpiece::TriDexelWorkpiece::sole_material(self)
    }

    fn material_at(&self, point: DVec3) -> Option<u8> {
        bench_workpiece::TriDexelWorkpiece::material_at_exact(self, point).ok().flatten()
    }

    fn dose_layer(&self) -> Option<&bench_workpiece::layers::DoseLayer> {
        Some(&self.layers().dose)
    }
}

/// Confirmed milling removal observed at the process boundary.
#[derive(Debug, Clone, Copy)]
pub struct MillingReading {
    /// Volume removed by this mill process since its creation, in cubic millimetres.
    pub removed_mm3: f64,
    /// The end of the most recent segment that removed material.
    pub time: SimTime,
    /// Cutter-tip position from a sweep that overlapped the stock before the edit, in part coordinates.
    pub tip_part_mm: Option<[f64; 3]>,
}

/// What an edit was made for; returned with its report.
#[derive(Debug, Clone, PartialEq)]
pub struct EditToken {
    /// Index of the process in the dispatcher.
    pub process: usize,
    /// Segment id.
    pub segment_id: u64,
    /// Tool that made the edit.
    pub tool: Option<ToolId>,
    /// Physical owner of cutter wear when the command was issued.
    pub assembly_id: Option<String>,
    /// Segment start.
    pub t0: SimTime,
    /// Segment end (the edit's time).
    pub t1: SimTime,
    /// Tool tip path length, mm.
    pub path_mm: f64,
    /// Spindle speed while cutting, rpm.
    pub rpm: f64,
    /// A locally verified cutter position for an individual milling edit.
    pub tip_part_mm: Option<[f64; 3]>,
}

/// An edit a process asks for.
#[derive(Debug, Clone)]
pub struct PendingEdit {
    /// Context for `on_edit_report`.
    pub token: EditToken,
    /// The edit.
    pub op: EditOp,
}

/// Edits and warnings of one call.
#[derive(Debug, Default)]
pub struct ProcessOutput {
    /// Edits, in the order to apply.
    pub edits: Vec<PendingEdit>,
    /// Warnings raised.
    pub warnings: Vec<Warning>,
    /// Spool facts (spec 05 5.11), for the simulator's runout input and the UI.
    pub facts: Vec<FilamentRemaining>,
    /// A process asks the bench to pause (spec 05 5.2.1).
    pub pause: bool,
    /// Evidence for collision warnings raised in this call, in the same order; positions are in the frame
    /// the process works in (stock coordinates), converted to the part frame by the host.
    pub collisions: Vec<bench_types::warning::CollisionEvidence>,
}

/// A machine process (milling, extrusion, laser, ...).
pub trait Process: Send {
    /// Stable name (`mill`), used as the change source.
    /// The state that applying the same motion again would rebuild; `None` if it cannot be written.
    fn save_state(&self) -> Option<Vec<u8>>;

    /// Restores [`Process::save_state`] into a process built from the same settings.
    #[must_use]
    fn load_state(&mut self, bytes: &[u8]) -> bool;

    /// Stable name (`mill`), used as the change source.
    fn name(&self) -> &'static str;
    /// Handles one segment; `process` is this process's dispatcher index (to put in edit tokens).
    fn on_segment(
        &mut self,
        process: usize,
        segment: &ToolMotionSegment,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    );
    /// Analyses the report of one of its edits; `workpiece` is the workpiece after the edit.
    fn on_edit_report(
        &mut self,
        token: &EditToken,
        report: &EditReport,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    );
    /// The workpiece was reset or replaced: forget per-workpiece state.
    fn on_reset(&mut self) {}
    /// Where the workpiece's frame (that of the segments) starts in the part frame.
    fn set_part_origin(&mut self, _origin: glam::DVec3) {}
    /// The extruder this process drives, for the snapshot (`None` for other processes).
    fn extruder_view(&self) -> Option<bench_types::snapshot::ExtruderView> {
        None
    }
    /// Puts a new spool of `length_mm` on `extruder`; `false` when this process does not own that extruder.
    fn replace_spool(&mut self, _extruder: &str, _length_mm: f64) -> bool {
        false
    }
    /// What this process has used up, for the snapshot.
    fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        Vec::new()
    }
    /// Takes the vises, fixtures and chucks, in the frame of the segments.
    fn set_fixtures(&mut self, _fixtures: &[crate::mill::holder::FixtureBox]) {}
    /// Cumulative milling removal and the last confirmed cut, for visual effects.
    fn milling_reading(&self) -> Option<MillingReading> {
        None
    }
    /// Counters for the UI as JSON.
    fn stats_json(&self) -> serde_json::Value;
}
