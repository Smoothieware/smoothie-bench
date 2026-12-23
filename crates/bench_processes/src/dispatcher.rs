//! Process dispatcher (spec 05 5.2.1): hands every segment to each process in registration order, applies the
//! edits they ask for to the workpiece in that order and returns each report to the process that asked.
use crate::fdm::spool::FilamentRemaining;
use crate::process::{PendingEdit, Process, ProcessOutput, WorkpieceQuery};
use bench_machine::ToolMotionSegment;
use bench_types::Warning;
use bench_workpiece::ops::EditOp;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::EditReport;
use bench_workpiece::TriDexelWorkpiece;

/// What one segment did to the workpiece.
#[derive(Debug, Default)]
pub struct SegmentResult {
    /// Reports of the edits applied, in order.
    pub reports: Vec<EditReport>,
    /// Warnings raised by the processes, and edit errors as warnings.
    pub warnings: Vec<Warning>,
    /// Spool facts of the extrusion processes.
    pub facts: Vec<FilamentRemaining>,
    /// A process asks the bench to pause.
    pub pause: bool,
    /// Evidence for the collision warnings among `warnings`.
    pub collisions: Vec<bench_types::warning::CollisionEvidence>,
}

/// The processes of one machine.
#[derive(Default)]
pub struct Dispatcher {
    processes: Vec<Box<dyn Process>>,
    coalesced_edits: u64,
    coalesced_segments: u64,
    /// The batching note was raised for this workpiece.
    noted: bool,
    /// A run held back at the end of a live call (see [`Dispatcher::on_segments_held`]); its edit is not yet
    /// in the workpiece.
    held: Option<Run>,
}

impl std::fmt::Debug for Dispatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dispatcher")
            .field("processes", &self.processes.iter().map(|p| p.name()).collect::<Vec<_>>())
            .field("coalesced_edits", &self.coalesced_edits)
            .field("coalesced_segments", &self.coalesced_segments)
            .field("noted", &self.noted)
            .field("held_segments", &self.held.as_ref().map(|run| run.count))
            .finish()
    }
}

/// Warning code of an edit the workpiece refused.
pub const WP_EDIT_FAILED: &str = "WP_EDIT_FAILED";

impl Dispatcher {
    /// Every process's state, in order and by name.
    #[must_use]
    pub fn save_state(&self) -> Option<Vec<u8>> {
        // A held run is an edit the workpiece does not have yet: the caller flushes first.
        if self.held.is_some() {
            return None;
        }
        let states = self
            .processes
            .iter()
            .map(|process| Some((process.name().to_string(), process.save_state()?)))
            .collect::<Option<Vec<_>>>()?;
        postcard::to_stdvec(&states).ok()
    }

    /// Restores [`Dispatcher::save_state`]; refuses a different set of processes.
    #[must_use]
    pub fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok(states) = postcard::from_bytes::<Vec<(String, Vec<u8>)>>(bytes) else { return false };
        self.held = None;
        states.len() == self.processes.len()
            && self.processes.iter_mut().zip(&states).all(|(process, (name, state))| {
                name == process.name() && process.load_state(state)
            })
    }

    /// Registers a process.
    pub fn add(&mut self, process: Box<dyn Process>) {
        self.processes.push(process);
    }

    /// Names of the registered processes.
    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        self.processes.iter().map(|p| p.name()).collect()
    }

    /// Removal reported by each milling process, keyed by its stable registration within the definition.
    pub fn milling_readings(&self) -> impl Iterator<Item = (usize, crate::process::MillingReading)> + '_ {
        self.processes.iter().enumerate().filter_map(|(id, process)| {
            process.milling_reading().map(|reading| (id, reading))
        })
    }

    /// Counters of every process, by name.
    #[must_use]
    pub fn stats_json(&self) -> serde_json::Value {
        let mut stats: serde_json::Map<String, serde_json::Value> =
            self.processes.iter().map(|p| (p.name().to_owned(), p.stats_json())).collect();
        if self.coalesced_edits > 0 {
            stats.insert("coalescing".to_owned(), self.coalescing_json());
        }
        serde_json::Value::Object(stats)
    }

    /// Runs one segment: every process decides against the workpiece as it stood before the segment, then the
    /// edits are applied in process order and analysed. `workpiece` is `None` when no workpiece exists (the
    /// processes still see the motion, against an empty query). Never coalesces.
    pub fn on_segment(
        &mut self,
        segment: &ToolMotionSegment,
        workpiece: Option<&mut TriDexelWorkpiece>,
    ) -> SegmentResult {
        self.on_segments(std::slice::from_ref(segment), workpiece, true).pop().unwrap_or_default()
    }

    /// Runs `segments` in order, one result per segment. In Optimized resolution mode (never in Full), with
    /// no precision window open and no probe active (`probe_active`), runs of consecutive collinear cutting
    /// segments of one tool are applied as ONE sweep of the whole run (at most
    /// `optimized_coalesce_max_segments` segments): the processes still decide segment by segment, but each
    /// decision sees the workpiece without the earlier edits of its run, and the run's report, with its
    /// warnings, is attached to the run's last segment (earlier segments of the run get empty reports). A
    /// run never crosses the end of `segments`, so the workpiece is complete when this returns.
    pub fn on_segments(
        &mut self,
        segments: &[ToolMotionSegment],
        workpiece: Option<&mut TriDexelWorkpiece>,
        probe_active: bool,
    ) -> Vec<SegmentResult> {
        self.run_segments(segments, workpiece, probe_active, false)
    }

    /// Like [`Dispatcher::on_segments`] for the live path, where the simulator hands over one segment per
    /// event: a run still open after the last segment is kept (`held`) and continues in the next call, so
    /// runs form across calls. The workpiece lacks the held run's edit until it is flushed, which happens
    /// when a segment does not continue it, when a probe or precision window is active, on
    /// [`Dispatcher::flush`] and on [`Dispatcher::on_reset`] (which drops it). The caller must call
    /// [`Dispatcher::flush`] before anything reads the workpiece, checkpoints or ends the stream. The report
    /// of a run that continued from an earlier call lands on the first result of the flushing call.
    pub fn on_segments_held(
        &mut self,
        segments: &[ToolMotionSegment],
        workpiece: Option<&mut TriDexelWorkpiece>,
        probe_active: bool,
    ) -> Vec<SegmentResult> {
        self.run_segments(segments, workpiece, probe_active, true)
    }

    /// Whether a run is held back (its edit is not in the workpiece yet).
    #[must_use]
    pub fn has_held(&self) -> bool {
        self.held.is_some()
    }

    /// Applies the held run, if any, and returns what it did (reports, warnings).
    pub fn flush(&mut self, workpiece: &mut TriDexelWorkpiece) -> SegmentResult {
        let mut result = SegmentResult::default();
        if let Some(mut run) = self.held.take() {
            run.last_position = 0;
            let mut out = ProcessOutput::default();
            self.apply_run(workpiece, &run, std::slice::from_mut(&mut result), &mut out);
            result.warnings.append(&mut out.warnings);
            result.facts.append(&mut out.facts);
            result.pause |= out.pause;
            result.collisions.append(&mut out.collisions);
        }
        result
    }

    fn run_segments(
        &mut self,
        segments: &[ToolMotionSegment],
        workpiece: Option<&mut TriDexelWorkpiece>,
        probe_active: bool,
        hold: bool,
    ) -> Vec<SegmentResult> {
        let mut results: Vec<SegmentResult> = segments.iter().map(|_| SegmentResult::default()).collect();
        let Some(wp) = workpiece else {
            self.held = None;
            for (result, segment) in results.iter_mut().zip(segments) {
                let mut out = ProcessOutput::default();
                for (index, process) in self.processes.iter_mut().enumerate() {
                    process.on_segment(index, segment, &NoWorkpiece, &mut out);
                }
                result.warnings = out.warnings;
                result.facts = out.facts;
                result.pause = out.pause;
                result.collisions = out.collisions;
            }
            return results;
        };
        let config = wp.config();
        let max_run = if config.resolution_mode == bench_workpiece::ops::ResolutionMode::Optimized
            && wp.precision_window().is_none()
            && !probe_active
        {
            usize::from(config.optimized_coalesce_max_segments)
        } else {
            1
        };
        let mut run: Option<Run> = self.held.take();
        if let Some(open) = &mut run {
            open.last_position = 0;
        }
        if max_run <= 1 && !results.is_empty() {
            if let Some(open) = run.take() {
                let mut out = ProcessOutput::default();
                self.apply_run(wp, &open, &mut results, &mut out);
                results[0].warnings.append(&mut out.warnings);
                results[0].collisions.append(&mut out.collisions);
            }
        }
        for (position, segment) in segments.iter().enumerate() {
            let mut out = ProcessOutput::default();
            for (index, process) in self.processes.iter_mut().enumerate() {
                process.on_segment(index, segment, &*wp, &mut out);
            }
            let edits = std::mem::take(&mut out.edits);
            let mut merged_here = false;
            for edit in edits {
                let mergeable = max_run > 1
                    && matches!(edit.op, EditOp::Subtract { .. })
                    && self.processes.get(edit.token.process).is_some_and(|p| p.name() == "mill");
                if mergeable {
                    merged_here = true;
                    if let Some(open) = run.as_mut() {
                        if open.count < max_run && open.merge(&edit) {
                            continue;
                        }
                    }
                    if let Some(open) = run.take() {
                        self.apply_run(wp, &open, &mut results, &mut out);
                    }
                    run = Some(Run::start(edit, position));
                    continue;
                }
                if let Some(open) = run.take() {
                    self.apply_run(wp, &open, &mut results, &mut out);
                }
                self.apply_edit(wp, &edit, position, &mut results, &mut out);
            }
            if !merged_here {
                if let Some(open) = run.take() {
                    self.apply_run(wp, &open, &mut results, &mut out);
                }
            }
            if let Some(open) = &mut run {
                open.last_position = position;
            }
            let result = &mut results[position];
            result.warnings.append(&mut out.warnings);
            result.facts.append(&mut out.facts);
            result.pause |= out.pause;
            result.collisions.append(&mut out.collisions);
        }
        if let Some(open) = run.take() {
            if hold && max_run > 1 {
                self.held = Some(open);
            } else {
                let mut out = ProcessOutput::default();
                self.apply_run(wp, &open, &mut results, &mut out);
                if let Some(last) = results.last_mut() {
                    last.warnings.append(&mut out.warnings);
                }
            }
        }
        results
    }

    /// Applies a coalesced run and attaches its report to the run's last segment.
    fn apply_run(
        &mut self,
        wp: &mut TriDexelWorkpiece,
        run: &Run,
        results: &mut [SegmentResult],
        out: &mut ProcessOutput,
    ) {
        let (position, count) = (run.last_position, run.count);
        if count > 1 {
            self.coalesced_edits += 1;
            self.coalesced_segments += u64::try_from(count).unwrap_or(0);
            if !self.noted {
                self.noted = true;
                out.warnings.push(Warning {
                    code: crate::warnings::MILL_REPORTS_BATCHED.to_owned(),
                    severity: bench_types::WarningSeverity::Info,
                    subject: Some("coalescing".to_owned()),
                    message: "Optimized resolution merges runs of collinear cutting segments: their edit reports and warnings are batched per run".to_owned(),
                });
            }
        }
        self.apply_edit(wp, &run.edit, position, results, out);
    }

    fn apply_edit(
        &mut self,
        wp: &mut TriDexelWorkpiece,
        edit: &PendingEdit,
        position: usize,
        results: &mut [SegmentResult],
        out: &mut ProcessOutput,
    ) {
        let Some(process) = self.processes.get_mut(edit.token.process) else { return };
        let source = ChangeSource::Process(process.name().to_owned());
        match wp.apply(&edit.op, edit.token.t1, &source) {
            Ok(report) => {
                process.on_edit_report(&edit.token, &report, &*wp, out);
                results[position].reports.push(report);
            }
            Err(error) => out.warnings.push(Warning {
                code: WP_EDIT_FAILED.to_owned(),
                severity: bench_types::WarningSeverity::Problem,
                subject: Some(process.name().to_owned()),
                message: error.to_string(),
            }),
        }
    }

    /// Counters of the coalescing: edits that merged several segments, and the segments they covered.
    #[must_use]
    pub fn coalescing_json(&self) -> serde_json::Value {
        serde_json::json!({
            "merged_edits": self.coalesced_edits,
            "merged_segments": self.coalesced_segments,
        })
    }

    /// Tells every process that the workpiece was reset or replaced.
    pub fn on_reset(&mut self) {
        self.noted = false;
        self.held = None;
        for process in &mut self.processes {
            process.on_reset();
        }
    }

    /// Tells every process where the workpiece's frame starts in the part frame.
    pub fn set_part_origin(&mut self, origin: glam::DVec3) {
        for process in &mut self.processes {
            process.set_part_origin(origin);
        }
    }

    /// Hands the fixtures, in the frame of the segments, to every process.
    pub fn set_fixtures(&mut self, fixtures: &[crate::mill::holder::FixtureBox]) {
        for process in &mut self.processes {
            process.set_fixtures(fixtures);
        }
    }

    /// The extruders, in process order.
    #[must_use]
    pub fn extruder_views(&self) -> Vec<bench_types::snapshot::ExtruderView> {
        self.processes.iter().filter_map(|p| p.extruder_view()).collect()
    }

    /// Every process's consumables, in process order.
    #[must_use]
    pub fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        self.processes.iter().flat_map(|p| p.consumables()).collect()
    }

    /// Puts a new spool on `extruder`; `false` when no process owns it.
    pub fn replace_spool(&mut self, extruder: &str, length_mm: f64) -> bool {
        self.processes.iter_mut().any(|p| p.replace_spool(extruder, length_mm))
    }
}

/// The query used when no workpiece exists.
struct NoWorkpiece;

impl WorkpieceQuery for NoWorkpiece {
    fn sweep_overlaps(&self, _sweep: &bench_workpiece::ops::StampSweep, _cutting_only: bool) -> bool {
        false
    }

    fn pitch_mm(&self) -> f64 {
        bench_types::workpiece::DEFAULT_PITCH_MM
    }

    fn surface_below(&self, _x: f64, _y: f64, _z: f64) -> Option<f64> {
        None
    }

    fn bottom_z(&self) -> f64 {
        0.0
    }

    fn bounds(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        None
    }

    fn material_at(&self, _point: glam::DVec3) -> Option<u8> {
        None
    }
}

/// Largest angle between a run's direction and the next segment's, as the sine of the angle.
const COLLINEAR_SIN: f64 = 1e-6;
/// Largest gap between a run's end and the next segment's start, mm.
const JOIN_MM: f64 = 1e-7;
/// Relative feed difference that still counts as the same feed.
const FEED_TOLERANCE: f64 = 1e-3;

/// A coalescing run: consecutive collinear cutting segments held as one edit.
struct Run {
    edit: PendingEdit,
    count: usize,
    /// Index (in the batch) of the last segment the run covers.
    last_position: usize,
}

#[allow(clippy::cast_precision_loss)]
fn feed_of(edit: &PendingEdit) -> f64 {
    let dt = edit.token.t1.0.saturating_sub(edit.token.t0.0) as f64 * 1e-6;
    if dt > 0.0 {
        edit.token.path_mm / dt
    } else {
        0.0
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

/// Whether `next` continues the cut held in `held` in a straight line with the same tool, body, pose axis and
/// feed.
fn continues(held: &PendingEdit, next: &PendingEdit) -> bool {
    let (EditOp::Subtract { sweep: held_sweep }, EditOp::Subtract { sweep: add }) = (&held.op, &next.op) else {
        return false;
    };
    let (a, b) = (&held_sweep.path, &add.path);
    let direction = a.end.position - a.start.position;
    let step = b.end.position - b.start.position;
    let (len, step_len) = (direction.length(), step.length());
    let feed = feed_of(next);
    let held_feed = feed_of(held);
    held_sweep.tag == add.tag
        && held.token.tool == next.token.tool
        && held.token.assembly_id == next.token.assembly_id
        && close(held.token.rpm, next.token.rpm)
        && close(a.max_substep_mm, b.max_substep_mm)
        && (a.end.position - b.start.position).length() <= JOIN_MM
        && [a.end.axis, b.start.axis, b.end.axis].iter().all(|axis| (*axis - a.start.axis).length() <= 1e-9)
        && close(a.start.roll, a.end.roll)
        && close(a.end.roll, b.start.roll)
        && close(b.start.roll, b.end.roll)
        && len > 0.0
        && step_len > 0.0
        && direction.cross(step).length() <= COLLINEAR_SIN * len * step_len
        && direction.dot(step) > 0.0
        && (feed - held_feed).abs() <= FEED_TOLERANCE * held_feed.max(feed)
        && held_sweep.body == add.body
}

impl Run {
    /// A run of one; `edit` must be a subtraction.
    fn start(edit: PendingEdit, position: usize) -> Self {
        Self { edit, count: 1, last_position: position }
    }

    /// Extends the run by `next` when it continues the same cut in a straight line; `false` leaves it as is.
    fn merge(&mut self, next: &PendingEdit) -> bool {
        if !continues(&self.edit, next) {
            return false;
        }
        let EditOp::Subtract { sweep: add } = &next.op else { return false };
        if let EditOp::Subtract { sweep } = &mut self.edit.op {
            sweep.path.end = add.path.end;
        }
        self.edit.token.path_mm += next.token.path_mm;
        self.edit.token.t1 = next.token.t1;
        self.edit.token.segment_id = next.token.segment_id;
        // Keep the tip from the last overlapping sweep even if the run ends in air.
        self.edit.token.tip_part_mm = next.token.tip_part_mm.or(self.edit.token.tip_part_mm);
        self.count += 1;
        true
    }
}
