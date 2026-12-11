//! The workpiece side of a machine session (plan 04 WP-30 to WP-36, spec 05 5.2): one tri-dexel workpiece per
//! session (M3), the process dispatcher that turns tool motion segments into edits, the change entries main
//! serves as the journal, and the summary carried in snapshots.
//!
//! Segments arrive in the machine frame of the part: the stock's minimum corner sits at `origin_in_machine_mm`,
//! so poses are shifted by that origin before the processes see them (fixed-table machines; assumption in the
//! M3 report).
mod checkpoint;
mod cutouts;
mod obstacles;
mod setup;

use crate::change_entries::{kind_name, reset_entry};
use crate::precision_host::{PrecisionHost, ProbeWindowSample};
use crate::process_setup::Libraries;
use crate::process_setup::{self, ExtruderSetup};
use crate::resolution_host::{FlowRequest, ResolutionHost, TickOutcome};
pub use crate::workpiece_config::{effective_mode, engine_config, engine_config_with, open_workpiece};
use crate::workpiece_replay::{replay, stock_volume_mm3};
use bench_machine::ToolMotionSegment;
use bench_processes::fdm::spool::FilamentRemaining;
use bench_processes::mill::holder::FixtureBox;
use bench_processes::{Dispatcher, LaserResponse, MillParams};
use bench_types::resolution::{
    FlowEvent, FlowStatus, ResolutionCommand, ResolutionMode, ResolutionPolicy, ResolutionStats,
};
use bench_types::snapshot::{CommandError, ControlCommand};
use bench_types::workpiece::StockShape;
use bench_types::workpiece::{WorkpieceChangeEntry, WorkpieceCreate, WorkpiecePatch, WorkpieceSummary};
use bench_types::{BenchLogger, SimTime, Warning, WarningSeverity};
use bench_workpiece::journal::{ChangeSource, JournalRead, WorkpieceChange};
use bench_workpiece::ops::EditOp;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::path::Path;
use std::time::{Duration, Instant};
mod part;
use part::{invalid, not_found, request_pitch};

/// Longest a summary's checksum may lag behind the workpiece while edits keep coming.
const CHECKSUM_EVERY: Duration = Duration::from_secs(1);

/// Most change entries kept for main between two drains.
const MAX_PENDING_CHANGES: usize = 4096;

// Keep one journal message safely below the control channel's packet limit. Large changes can
// still be obtained by refreshing the authoritative tile index at the committed version.
const MAX_JOURNAL_BATCH_BYTES: usize = bench_wire::ipc::MAX_MESSAGE_BYTES / 2;

/// The session's workpiece and processes.
pub struct WorkpieceHost {
    dispatcher: Dispatcher,
    params: MillParams,
    /// Fixtures in the part frame, and the segment-frame origin they were last handed to the processes for.
    fixtures: (Vec<FixtureBox>, Option<DVec3>),
    pause_requested: bool,
    /// Extruders of the machine definition (one extrusion process each).
    extruders: Vec<ExtruderSetup>,
    lasers: Vec<bench_processes::LaserParams>,
    cutouts: cutouts::Cutouts,
    workpiece: Option<Active>,
    threads: usize,
    epoch: u32,
    changes: Vec<WorkpieceChangeEntry>,
    resolution: ResolutionHost,
    precision: PrecisionHost,
    /// Session defaults of the resolution policy (a create's `inherit` mode takes this mode).
    defaults: ResolutionPolicy,
    libraries: Libraries,
    /// Simulated time of the latest segment (stamps level changes in the journal).
    sim_time: SimTime,
    /// Warnings and facts of a held run flushed outside a segment call, returned by the next call.
    flushed: (Vec<Warning>, Vec<FilamentRemaining>),
}

struct Active {
    request: WorkpieceCreate,
    wp: TriDexelWorkpiece,
    /// A motion segment has run since the stock was created.
    has_motion: bool,
    initial_volume_mm3: f64,
    removed_mm3: f64,
    added_mm3: f64,
    /// The workshop said nothing holds the stock down.
    is_unheld: bool,
    /// The unheld warning was raised since the stock was last reported unheld.
    has_warned_unheld: bool,
    /// Checksum and the version it belongs to, and when it was computed.
    checksum: (u64, u64, Option<Instant>),
    /// Version seen by the previous summary (equal twice in a row: the workpiece is idle).
    summarised: u64,
}

/// Cutting stock that nothing holds: the part stays where it is, only the warning says what a real one risks.
fn unheld_warning(workpiece_id: &str) -> Warning {
    Warning {
        code: bench_types::warning::WKS_PART_NOT_HELD.into(),
        severity: WarningSeverity::Caution,
        subject: Some(workpiece_id.to_owned()),
        message: "a tool is cutting a part that nothing holds down; clamp, vise, glue or tape it".into(),
    }
}

impl WorkpieceHost {
    /// A host whose milling process uses `params`, editing on `threads` workers.
    #[must_use]
    pub fn new(params: MillParams, threads: usize) -> Self {
        Self {
            dispatcher: process_setup::dispatcher(&params, &[], &[], &Libraries::default()),
            params,
            fixtures: (Vec::new(), None),
            pause_requested: false,
            extruders: Vec::new(),
            lasers: Vec::new(),
            cutouts: cutouts::Cutouts::default(),
            workpiece: None,
            threads: threads.max(1),
            epoch: 0,
            changes: Vec::new(),
            resolution: ResolutionHost::new(ResolutionPolicy::default(), threads.max(1)),
            precision: PrecisionHost::default(),
            defaults: ResolutionPolicy::default(),
            libraries: Libraries::default(),
            sim_time: SimTime(0),
            flushed: (Vec::new(), Vec::new()),
        }
    }

    /// Edit workers of workpieces created from now on (at least 1; the result never depends on it).
    pub fn set_threads(&mut self, threads: usize) {
        self.threads = threads.max(1);
    }

    /// The session's tool and material libraries.
    #[must_use]
    pub fn libraries(&self) -> &Libraries {
        &self.libraries
    }

    /// Creates the session's workpiece (M3: one per session, a second create replaces it).
    ///
    /// # Errors
    /// `command.invalid_argument` for a bad request, `workpiece.create_failed` when the engine refuses it.
    pub fn create(&mut self, json: &str) -> Result<(), CommandError> {
        let request: WorkpieceCreate =
            serde_json::from_str(json).map_err(|e| invalid(format!("workpiece request: {e}")))?;
        self.create_from_request(request)
    }

    fn create_from_request(&mut self, request: WorkpieceCreate) -> Result<(), CommandError> {
        let (mut wp, mode) =
            open_workpiece(&request, &self.defaults, &self.libraries.materials, self.epoch + 1)?;
        // A saved workpiece keeps the pitch of its file, whatever the request says.
        let request = WorkpieceCreate { pitch_mm: wp.config().full_pitch_mm, ..request };
        wp.set_threads(self.threads)
            .map_err(|e| CommandError::new("workpiece.create_failed", e.to_string()))?;
        self.epoch += 1;
        let initial_volume_mm3 = wp.volume().total_mm3;
        let checksum = (wp.version(), wp.checksum(), None);
        self.workpiece = Some(Active {
            request,
            wp,
            has_motion: false,
            initial_volume_mm3,
            removed_mm3: 0.0,
            is_unheld: false,
            has_warned_unheld: false,
            added_mm3: 0.0,
            checksum,
            summarised: 0,
        });
        self.changes.clear();
        self.dispatcher.on_reset();
        self.push_reset(SimTime(0));
        let policy = ResolutionPolicy {
            mode,
            full_pitch_mm: request_pitch(self.workpiece.as_ref()),
            ..self.defaults.clone()
        };
        self.precision.reset();
        self.resolution.attach(self.workpiece.as_ref().map(|a| &a.wp), policy);
        Ok(())
    }

    /// Restores the initial stock (`epoch` increments).
    ///
    /// # Errors
    /// `workpiece.not_found`.
    pub fn reset(&mut self, id: &str) -> Result<(), CommandError> {
        let Some(active) = self.workpiece.as_ref().filter(|active| active.request.id == id) else {
            return Err(not_found(id));
        };
        self.create_from_request(active.request.clone())
    }

    /// Restores the active stock, when the session has one.
    pub(crate) fn reset_active(&mut self) -> Result<(), CommandError> {
        match &self.workpiece {
            Some(active) => self.create_from_request(active.request.clone()),
            None => Ok(()),
        }
    }

    /// Takes the connected body around `seed` (workpiece frame) out of the workpiece.
    ///
    /// # Errors
    /// `workpiece.not_found`, `command.invalid_argument` when the point is not in material.
    pub fn remove_body(&mut self, id: &str, seed: DVec3) -> Result<(), CommandError> {
        let time = self.sim_time;
        let Some(active) = self.workpiece.as_mut().filter(|active| active.request.id == id) else {
            return Err(not_found(id));
        };
        let before = active.wp.version();
        let report = active
            .wp
            .apply(&EditOp::DeleteConnectedBody { seed }, time, &ChangeSource::User)
            .map_err(|error| invalid(format!("remove body: {error}")))?;
        if active.wp.version() == before {
            return Err(invalid(format!("no material at {seed}")));
        }
        active.removed_mm3 += report.removed_volume_mm3;
        self.collect(before);
        Ok(())
    }

    /// Renames or moves the workpiece. Moving changes how the tool maps onto the part, so it needs a paused
    /// session or a stock no motion has reached; turning rebuilds the stock, so it needs unedited stock.
    ///
    /// # Errors
    /// `workpiece.not_found`, `command.invalid_argument`, `command.state_conflict`.
    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    pub fn update(&mut self, id: &str, patch: &str, is_paused: bool) -> Result<(), CommandError> {
        let patch: WorkpiecePatch =
            serde_json::from_str(patch).map_err(|e| invalid(format!("workpiece patch: {e}")))?;
        let Some(active) = self.workpiece.as_mut().filter(|active| active.request.id == id) else {
            return Err(not_found(id));
        };
        if let Some(is_held) = patch.is_held {
            active.is_unheld = !is_held;
            active.has_warned_unheld &= !is_held;
            if patch.name.is_none() && patch.origin_in_machine_mm.is_none() && patch.orientation_deg.is_none()
            {
                return Ok(());
            }
        }
        let conflict = |message: &str| CommandError::new("command.state_conflict", message);
        if !is_paused && active.has_motion {
            return Err(conflict("pause the session to change a workpiece after motion has started"));
        }
        let mut request = active.request.clone();
        if let Some(name) = patch.name {
            request.name = name;
        }
        if let Some(origin) = patch.origin_in_machine_mm {
            request.origin_in_machine_mm = origin;
        }
        #[allow(clippy::float_cmp)] // only an actually different turn recreates the stock
        let turned = patch.orientation_deg.filter(|turn| *turn != request.rotation_deg);
        if let Some(turn) = turned {
            if active.removed_mm3 != 0.0 || active.added_mm3 != 0.0 {
                return Err(conflict("a machined or printed workpiece cannot be turned; reset it first"));
            }
            request.rotation_deg = turn;
            let is_unheld = active.is_unheld;
            self.create_from_request(request)?;
            // The rebuilt stock is the same piece of material, so it is held exactly as before.
            if let Some(rebuilt) = self.workpiece.as_mut() {
                rebuilt.is_unheld = is_unheld;
            }
            return Ok(());
        }
        #[allow(clippy::float_cmp)] // any change of the stored origin counts
        let has_moved = request.origin_in_machine_mm != active.request.origin_in_machine_mm;
        active.request = request;
        if has_moved {
            self.precision.reset();
        }
        Ok(())
    }

    /// Removes the workpiece.
    ///
    /// # Errors
    /// `workpiece.not_found`.
    pub fn delete(&mut self, id: &str) -> Result<(), CommandError> {
        self.stash_flush();
        match &self.workpiece {
            Some(active) if active.request.id == id => {
                self.workpiece = None;
                self.epoch += 1;
                self.changes.clear();
                self.precision.reset();
                self.resolution.attach(None, self.defaults.clone());
                Ok(())
            }
            _ => Err(not_found(id)),
        }
    }

    /// The workpiece, when one exists.
    #[must_use]
    pub fn workpiece(&self) -> Option<&TriDexelWorkpiece> {
        self.workpiece.as_ref().map(|a| &a.wp)
    }

    /// Identifier of the active workpiece.
    pub(crate) fn workpiece_id(&self) -> Option<&str> {
        self.workpiece.as_ref().map(|active| active.request.id.as_str())
    }

    /// Origin of the stock in the machine's part frame.
    pub(crate) fn workpiece_origin(&self) -> DVec3 {
        self.workpiece.as_ref().map_or(DVec3::ZERO, |a| DVec3::from_array(a.request.origin_in_machine_mm))
    }

    /// Runs one segment through the processes; returns their warnings and spool facts. Never coalesces.
    pub fn on_segment(&mut self, segment: &ToolMotionSegment) -> (Vec<Warning>, Vec<FilamentRemaining>) {
        self.on_segments(std::slice::from_ref(segment), true)
    }

    /// Runs `segments` in order through the processes; returns all their warnings and spool facts. In Optimized
    /// resolution mode, without a probe (`probe_active`), runs of collinear cutting segments are applied as one
    /// sweep with batched reports (see `Dispatcher::on_segments`); the workpiece is complete on return.
    pub fn on_segments(
        &mut self,
        segments: &[ToolMotionSegment],
        probe_active: bool,
    ) -> (Vec<Warning>, Vec<FilamentRemaining>) {
        self.run_segments(segments, probe_active, false)
    }

    /// The live path: like [`WorkpieceHost::on_segments`], but a coalescing run still open after the last
    /// segment is held and continues in the next call (the simulator hands over one segment per event). The
    /// workpiece lacks the held run's edit until [`WorkpieceHost::flush_held`]; the caller flushes before
    /// anything reads the workpiece, probes, checkpoints or ends the stream.
    pub fn on_segments_live(
        &mut self,
        segments: &[ToolMotionSegment],
        probe_active: bool,
    ) -> (Vec<Warning>, Vec<FilamentRemaining>) {
        self.run_segments(segments, probe_active, true)
    }

    /// Whether a coalescing run is held back.
    #[must_use]
    pub fn has_held(&self) -> bool {
        self.dispatcher.has_held()
    }

    /// Applies the held coalescing run, if any, so the workpiece is complete; returns its warnings and
    /// spool facts.
    pub fn flush_held(&mut self) -> (Vec<Warning>, Vec<FilamentRemaining>) {
        let (mut warnings, mut facts) = std::mem::take(&mut self.flushed);
        let Some(active) = &mut self.workpiece else { return (warnings, facts) };
        if !self.dispatcher.has_held() {
            return (warnings, facts);
        }
        let before = active.wp.version();
        let mut result = self.dispatcher.flush(&mut active.wp);
        let removed: f64 = result.reports.iter().map(|report| report.removed_volume_mm3).sum();
        active.removed_mm3 += removed;
        active.added_mm3 += result.reports.iter().map(|report| report.added_volume_mm3).sum::<f64>();
        self.pause_requested |= result.pause;
        if removed > 0.0 && active.is_unheld && !active.has_warned_unheld {
            active.has_warned_unheld = true;
            result.warnings.push(unheld_warning(&active.request.id));
        }
        warnings.append(&mut result.warnings);
        facts.append(&mut result.facts);
        if active.wp.version() != before {
            self.collect(before);
        }
        (warnings, facts)
    }

    /// Flushes the held run before a command changes or reads the workpiece; its outputs go to the next
    /// segment call.
    fn stash_flush(&mut self) {
        if self.dispatcher.has_held() {
            self.flushed = self.flush_held();
        }
    }

    fn run_segments(
        &mut self,
        segments: &[ToolMotionSegment],
        probe_active: bool,
        hold: bool,
    ) -> (Vec<Warning>, Vec<FilamentRemaining>) {
        let origin = self.workpiece_origin();
        self.place_fixtures(origin);
        let (mut warnings, mut facts) = std::mem::take(&mut self.flushed);
        if let Some(active) = &mut self.workpiece {
            // Dwells arrive while the machine stands still; only a pose change counts as motion.
            active.has_motion |= segments.iter().any(|s| s.from_machine != s.to_machine);
        }
        let Some(active) = &mut self.workpiece else {
            for segment in segments {
                let result = self.dispatcher.on_segment(segment, None);
                self.pause_requested |= result.pause;
                warnings.extend(result.warnings);
                facts.extend(result.facts);
            }
            return (warnings, facts);
        };
        self.dispatcher.set_part_origin(origin);
        let locals: Vec<ToolMotionSegment> = segments
            .iter()
            .map(|segment| {
                let mut local = segment.clone();
                local.from.translation -= origin;
                local.to.translation -= origin;
                local
            })
            .collect();
        let before = active.wp.version();
        let results = if hold {
            self.dispatcher.on_segments_held(&locals, Some(&mut active.wp), probe_active)
        } else {
            self.dispatcher.on_segments(&locals, Some(&mut active.wp), probe_active)
        };
        for ((segment, local), mut result) in segments.iter().zip(&locals).zip(results) {
            let Some(active) = self.workpiece.as_mut() else { break };
            for report in &result.reports {
                active.removed_mm3 += report.removed_volume_mm3;
                active.added_mm3 += report.added_volume_mm3;
            }
            self.pause_requested |= result.pause;
            self.sim_time = segment.t1;
            let removed: f64 = result.reports.iter().map(|report| report.removed_volume_mm3).sum();
            active.removed_mm3 += self.cutouts.after(segment, removed, &mut active.wp);
            // Only a cutting tool pushes on the part; a laser beam takes material without touching it.
            if removed > 0.0 && segment.laser_power <= 0.0 && active.is_unheld && !active.has_warned_unheld {
                active.has_warned_unheld = true;
                result.warnings.push(unheld_warning(&active.request.id));
            }
            if let Some(tool) = segment.tool.as_ref().and_then(|id| self.libraries.tools.get(id)) {
                let dt_s = segment.t1.0.saturating_sub(segment.t0.0) as f64 * 1e-6;
                let delta = local.to.translation - local.from.translation;
                let velocity = if dt_s > 0.0 { delta / dt_s } else { DVec3::ZERO };
                self.resolution.set_tool(&active.wp, local.to.translation, tool.diameter_mm / 2.0, velocity);
            }
            let dt_s = segment.t1.0.saturating_sub(segment.t0.0) as f64 * 1e-6;
            for e in self
                .extruders
                .iter()
                .filter(|e| segment.extruder_delta_mm.get(e.params.index) > Some(&0.0))
            {
                let (a, b) = (
                    local.from.compose(&e.params.nozzle_from_tool),
                    local.to.compose(&e.params.nozzle_from_tool),
                );
                let velocity =
                    if dt_s > 0.0 { (b.translation - a.translation) / dt_s } else { DVec3::ZERO };
                self.resolution.set_nozzle(
                    &active.wp,
                    &e.params.extruder_id,
                    b.translation,
                    e.params.nozzle_mm,
                    velocity,
                );
            }
            if segment.laser_power > 0.0 && !self.lasers.is_empty() {
                let velocity = if dt_s > 0.0 {
                    (local.to.translation - local.from.translation) / dt_s
                } else {
                    DVec3::ZERO
                };
                self.resolution.set_beam(&active.wp, local.to.translation, velocity);
            }
            warnings.append(&mut result.warnings);
            facts.append(&mut result.facts);
        }
        let changed = self.workpiece.as_ref().is_some_and(|active| active.wp.version() != before);
        if changed {
            self.collect(before);
        }
        (warnings, facts)
    }

    /// A segment cut with a tool the library does not hold has no recorded length or shape.
    pub(crate) fn unknown_tool_warning(&self, segment: &ToolMotionSegment) -> Option<Warning> {
        let id = segment.tool.as_ref().filter(|id| self.libraries.tools.get(id).is_none())?;
        Some(Warning {
            code: "ATC_TOOL_LENGTH_UNKNOWN".into(),
            severity: WarningSeverity::Caution,
            subject: Some(id.as_str().to_owned()),
            message: format!("tool {} is not in the tool library; no length is recorded for it", id.as_str()),
        })
    }

    /// Change entries since `version` from the engine journal into the pending list.
    fn collect(&mut self, since: u64) {
        let Some(active) = &self.workpiece else { return };
        match active.wp.journal().changes_since(since) {
            JournalRead::Changes(changes) => {
                for change in changes {
                    self.push_change(&change);
                }
            }
            JournalRead::TooOld { .. } | JournalRead::Reset { .. } => self.push_reset(SimTime(0)),
        }
    }

    fn push_change(&mut self, change: &WorkpieceChange) {
        if self.changes.len() >= MAX_PENDING_CHANGES {
            self.coalesce();
        }
        self.changes.push(WorkpieceChangeEntry {
            version: change.version,
            kind: kind_name(&change.kind).into(),
            tiles: change.tiles.iter().map(ToString::to_string).collect(),
            source: match &change.source {
                ChangeSource::Process(name) => name.clone(),
                ChangeSource::User => "user".into(),
                ChangeSource::Planner => "planner".into(),
            },
            sim_time_us: change.sim_time.0,
        });
    }

    /// Merges the pending entries into one edit entry (union of the tiles, newest version) so that no
    /// version range is lost when main drains late.
    fn coalesce(&mut self) {
        let Some(last) = self.changes.last() else { return };
        if self.changes.iter().any(|c| c.kind == "reset") {
            let (version, sim_time_us) = (last.version, last.sim_time_us);
            self.changes.clear();
            self.changes.push(reset_entry(version, sim_time_us));
            return;
        }
        let mut tiles: Vec<String> = self.changes.iter().flat_map(|c| c.tiles.iter().cloned()).collect();
        tiles.sort_unstable();
        tiles.dedup();
        let merged = WorkpieceChangeEntry { tiles, source: "coalesced".into(), ..last.clone() };
        self.changes.clear();
        self.changes.push(merged);
    }

    fn push_reset(&mut self, time: SimTime) {
        let version = self.workpiece.as_ref().map_or(0, |a| a.wp.version());
        self.changes.push(reset_entry(version, time.0));
    }

    /// Takes the change entries gathered since the last call, with the workpiece id and epoch.
    pub fn drain_changes(&mut self) -> Option<(String, u32, Vec<WorkpieceChangeEntry>)> {
        if self.changes.is_empty() {
            return None;
        }
        let active = self.workpiece.as_ref()?;
        let mut changes = std::mem::take(&mut self.changes);
        let bytes: usize = changes
            .iter()
            .map(|change| {
                64 + change.source.len()
                    + change.kind.len()
                    + change.tiles.iter().map(|id| id.len() + 4).sum::<usize>()
            })
            .sum();
        if bytes >= MAX_JOURNAL_BATCH_BYTES {
            changes = vec![reset_entry(active.wp.version(), self.sim_time.0)];
        }
        Some((active.request.id.clone(), self.epoch, changes))
    }

    /// Store epoch: changes whenever clients must drop their caches.
    #[must_use]
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Current workpiece version (0 without a workpiece).
    #[must_use]
    pub fn version(&self) -> u64 {
        self.workpiece.as_ref().map_or(0, |a| a.wp.version())
    }

    /// Workpiece description for snapshots and the API. The volume comes from the edit reports; the checksum
    /// is recomputed when the workpiece went idle since the previous summary or at most every second.
    pub fn summary(&mut self, now: Instant) -> Option<WorkpieceSummary> {
        let epoch = self.epoch;
        let active = self.workpiece.as_mut()?;
        let version = active.wp.version();
        let (sum_version, _, at) = active.checksum;
        let idle = version == active.summarised;
        if sum_version != version && (idle || at.is_none_or(|t| now.duration_since(t) >= CHECKSUM_EVERY)) {
            active.checksum = (version, active.wp.checksum(), Some(now));
        }
        active.summarised = version;
        let wp = &active.wp;
        let config = wp.config();
        let stats = wp.stats();
        let mut notes = wp.notes().to_vec();
        if active.checksum.0 != version {
            notes.push(format!("checksum is of version {}", active.checksum.0));
        }
        Some(WorkpieceSummary {
            id: active.request.id.clone(),
            name: active.request.name.clone(),
            full_pitch_mm: config.full_pitch_mm,
            mode: match config.resolution_mode {
                ResolutionMode::Full => "full".into(),
                ResolutionMode::Optimized => "optimized".into(),
            },
            bounds_min_mm: config.bounds_min.to_array(),
            bounds_max_mm: config.bounds_max.to_array(),
            origin_in_machine_mm: active.request.origin_in_machine_mm,
            cell_edge_mm: config.full_pitch_mm * 256.0,
            tile_edge_nominal: 32,
            tile_count_allocated: stats.tiles,
            memory_bytes: stats.memory_bytes,
            materials_present: vec![active.request.material.clone()],
            epoch,
            version,
            volume_mm3: active.initial_volume_mm3 - active.removed_mm3 + active.added_mm3,
            removed_mm3: active.removed_mm3,
            checksum: format!("{:016x}", active.checksum.1),
            frame: "part".into(),
            notes,
        })
    }

    /// Handles the workpiece commands; `None` for any other command.
    pub fn command(&mut self, command: &ControlCommand) -> Option<Result<(), CommandError>> {
        self.stash_flush();
        Some(match command {
            ControlCommand::CreateWorkpiece(json) => self.create(json),
            ControlCommand::DeleteWorkpiece { id } => self.delete(id),
            ControlCommand::ResetWorkpiece { id } => self.reset(id),
            ControlCommand::RemoveBody { id, seed_mm } => self.remove_body(id, DVec3::from_array(*seed_mm)),
            ControlCommand::ExportWorkpiece { id, format, path, level } => {
                self.export(id, format, Path::new(path), *level)
            }
            _ => return None,
        })
    }
}
