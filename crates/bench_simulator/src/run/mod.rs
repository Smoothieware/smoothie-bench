//! The simulator loop (plan 03 step 3.11): ingest items -> per-board generation tracking -> `Machine::apply` ->
//! outputs (input overrides back to the owning board, warnings into the snapshot, tool motion segments through
//! the processes into the workpiece, `workpiece_host.rs`) -> grants -> snapshots.
//!
//! `Simulation` holds no sockets: the control loop (`control.rs`) and the tests feed it `PipelineItem`s and give
//! it a [`ReturnSink`]; writes to a board are queued per slot and flushed in order (overrides before grants).
use crate::boards::{slot_of, Admit, BoardTrack};
use crate::definition::Loaded;
use crate::flow_control::FlowControl;
use crate::pace::SpeedClock;
use crate::resolution_host::{FlowRequest, TickOutcome};
use crate::sink::{ReturnOp, ReturnSink};
use crate::snapshot::{push_contextual_warning, push_warning, severity_of, PublishClock, WarningLog};
use crate::workpiece_host::WorkpieceHost;
use bench_ingest::event::{BenchEvent, BenchEventKind, EventPosition};
use bench_ingest::pipeline::PipelineItem;
use bench_machine::{state::InputAuthority, Machine, MachineOutput, ResetReason, ToolMotionSegment};
use bench_types::snapshot::{
    CommandError, ControlCommand, SessionState, SnapshotCounters, MAX_LIVE_PLAYBACK_SPEED,
    MAX_PLAYBACK_SPEED, MIN_PLAYBACK_SPEED,
};
use bench_types::warning;
use bench_types::{BenchLogger, LogEvent, SimTime, Warning};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Most items handled per pump before pacing and publishing get a turn.
mod checkpoint;
#[cfg(test)]
pub(crate) use checkpoint::differences as state_differences;
mod endstops;
mod flow;
mod live_step;
mod path;
mod probes;
mod report;
mod setup;
mod unread;

pub use flow::session_flow_config;
mod part;
pub use part::pump;
pub(crate) use part::pump_items;
use part::{dispatch, no_definition};

const ITEMS_PER_PUMP: usize = 64;
/// A turn also ends once its items took this long, so control requests are answered between them even when
/// each item is heavy (full-resolution replay); item order, and so the result, does not change.
const PUMP_TIME_BUDGET: std::time::Duration = std::time::Duration::from_millis(50);

/// Longest spool a replacement accepts (10 km), mm.
const MAX_SPOOL_MM: f64 = 1.0e7;

/// What a live session does with the workpiece when a board restarts (spec 06 section 6.8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartPolicy {
    /// The part is still in the machine.
    Keep,
    /// Restore the initial stock.
    Reset,
    /// Keep it and wait for the user to answer.
    Ask,
}

impl RestartPolicy {
    /// Reads the settings value; an unknown name keeps the workpiece.
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name {
            "reset_workpiece" => Self::Reset,
            "ask" => Self::Ask,
            _ => Self::Keep,
        }
    }
}

/// The simulation state of one machine session.
#[allow(clippy::struct_excessive_bools)] // independent flags
pub struct Simulation {
    machine_id: String,
    generation: u32,
    setup: Option<Loaded>,
    machine: Option<Machine>,
    input_history_epoch: u64,
    published_input_revision: u64,
    /// Motion state to apply after the board's first declaration (replay of a mid-generation recording).
    initial_motion: Option<bench_machine::Baseline>,
    failed: Option<String>,
    boards: Vec<BoardTrack>,
    detached_drops: BTreeMap<u8, u64>,
    paused: bool,
    strict_compatibility: bool,
    restart_policy: RestartPolicy,
    restart_answer_required: bool,
    is_replay: bool,
    speed: f64,
    is_unpaced: bool,
    speed_clock: Option<SpeedClock>,
    warnings: WarningLog,
    counters: SnapshotCounters,
    pending: BTreeMap<u8, Vec<ReturnOp>>,
    source_event: Option<EventPosition>,
    replay_probe_pacing: Option<bench_types::api::ProbePacing>,
    recording: Option<bench_types::snapshot::RecordingStatus>,
    publish: PublishClock,
    snapshot_id: u64,
    state: SessionState,
    logger: Arc<dyn BenchLogger>,
    host: WorkpieceHost,
    segments: Vec<ToolMotionSegment>,
    path: path::PathTrace,
    probes: BTreeMap<String, probes::ProbeTrack>,
    collision_meshes: probes::CollisionMeshes,
    stock_probe_mesh: probes::StockProbeMesh,
    mesh_data_dir: std::path::PathBuf,
    probe_results: probes::ProbeLog,
    /// What the user last fitted to the first tool mount; a reset or reload keeps it, as the machine would.
    #[allow(clippy::option_option)]
    // None: never chosen by hand; Some(None): the mount was emptied by hand.
    hand_tool: Option<Option<bench_types::ToolId>>,
    probe_pacing_mode: bench_types::api::ProbePacing,
    timeline: crate::timeline::Timeline,
    flow: FlowControl,
    flow_sampled_ms: Option<u64>,
    flow_since_unix_ms: u64,
    rates: flow::FlowRates,
    first_grant_sent: bool,
    queue_fill: f64,
    /// Simulated time (µs) of the newest event the ingest layer queued (0 when unknown: replay, tests).
    received_us: u64,
    resolution_load: TickOutcome,
    /// Wall time of the latest pace, ms (resolution commands use it).
    wall_ms: u64,
    unread_inputs: unread::UnreadInputs,
    return_path_reported: bool,
}

impl Simulation {
    pub(crate) fn workpiece_op_count(&self) -> usize {
        self.host.workpiece().map_or(0, |workpiece| workpiece.op_log().len())
    }

    /// A simulation without a machine (passthrough: boards are read and paced, nothing is modelled).
    pub fn new(machine_id: &str, generation: u32, logger: Arc<dyn BenchLogger>) -> Self {
        Self {
            machine_id: machine_id.into(),
            generation,
            setup: None,
            machine: None,
            input_history_epoch: 0,
            published_input_revision: 0,
            initial_motion: None,
            failed: None,
            boards: Vec::new(),
            detached_drops: BTreeMap::new(),
            paused: false,
            strict_compatibility: false,
            restart_policy: RestartPolicy::Keep,
            restart_answer_required: false,
            is_replay: false,
            speed: 1.0,
            is_unpaced: false,
            speed_clock: None,
            warnings: WarningLog::default(),
            counters: SnapshotCounters::default(),
            pending: BTreeMap::new(),
            source_event: None,
            replay_probe_pacing: None,
            recording: None,
            publish: PublishClock::default(),
            snapshot_id: 0,
            state: SessionState::Starting,
            logger,
            host: WorkpieceHost::default(),
            segments: Vec::new(),
            path: path::PathTrace::default(),
            probes: BTreeMap::new(),
            stock_probe_mesh: probes::StockProbeMesh::default(),
            collision_meshes: probes::CollisionMeshes::default(),
            mesh_data_dir: std::path::PathBuf::new(),
            probe_results: probes::ProbeLog::default(),
            hand_tool: None,
            probe_pacing_mode: bench_types::api::ProbePacing::default(),
            timeline: crate::timeline::Timeline::default(),
            flow: FlowControl::new(session_flow_config()),
            flow_sampled_ms: None,
            rates: flow::FlowRates::default(),
            flow_since_unix_ms: 0,
            first_grant_sent: false,
            queue_fill: 0.0,
            received_us: 0,
            resolution_load: TickOutcome::default(),
            wall_ms: 0,
            unread_inputs: unread::UnreadInputs::new(),
            return_path_reported: false,
        }
    }

    /// Marks this simulation as a replay of a recording.
    #[doc(hidden)]
    pub fn configure_replay_speed(&mut self, speed: Option<f64>) {
        self.is_replay = true;
        self.is_unpaced = speed.is_none();
        self.speed = speed.unwrap_or(1.0);
    }

    pub(crate) fn configure_probe_answer_replay(&mut self, pacing: Option<bench_types::api::ProbePacing>) {
        self.replay_probe_pacing = pacing;
    }

    pub(crate) fn timeline(&mut self) -> &mut crate::timeline::Timeline {
        &mut self.timeline
    }

    pub(crate) fn recording_hold_starts(&self) -> impl Iterator<Item = bench_ingest::sbrec::HoldUpdate> + '_ {
        self.timeline.hold_starts()
    }

    pub(crate) fn recording_hold_cutoff(
        &self,
        wall_us: u64,
    ) -> impl Iterator<Item = bench_ingest::sbrec::HoldUpdate> + '_ {
        let sim_time = self.boards.first().map_or(0, |board| board.sim_time_us);
        self.timeline.hold_cutoff(sim_time, wall_us)
    }

    pub(crate) fn probe_pacing_mode(&self) -> bench_types::api::ProbePacing {
        self.probe_pacing_mode
    }

    pub(crate) fn replay_speed(&self) -> Option<f64> {
        (!self.is_unpaced).then_some(self.speed)
    }

    #[allow(clippy::needless_pass_by_value)] // the call takes ownership of the context
    pub(crate) fn query(
        &self,
        query: bench_wire::ipc::SimQuery,
        recording_timeline: Option<&crate::timeline::Timeline>,
    ) -> Result<String, CommandError> {
        use bench_wire::ipc::SimQuery;
        let loaded = || self.setup.as_ref().filter(|_| self.machine.is_some()).ok_or_else(no_definition);
        let result = match query {
            SimQuery::ToolPath { from_us, to_us, max_points } => {
                self.path.encode(from_us, to_us, usize::from(max_points))
            }
            SimQuery::KinematicTree => serde_json::to_string(&loaded()?.definition.tree),
            SimQuery::MachineDefinition => serde_json::to_string(loaded()?.definition.as_ref()),
            SimQuery::ProbeResults { since_index } => {
                serde_json::to_string(&self.probe_results.after(since_index, self.probe_pacing_mode))
            }
            SimQuery::ProbeUpdates { since_index, after_revision } => {
                serde_json::to_string(&self.probe_results.updates(since_index, after_revision))
            }
            SimQuery::DrivenInputs => {
                serde_json::to_string(&self.machine.as_ref().ok_or_else(no_definition)?.driven_inputs())
            }
            SimQuery::InputUpdates { after_revision } => {
                let (dropped, items) = self.machine.as_ref().map_or_else(
                    || (0, Vec::new()),
                    |machine| machine.input_changes_after(after_revision, 8),
                );
                serde_json::to_string(&bench_wire::ipc::InputUpdates {
                    generation: self.generation,
                    epoch: self.input_history_epoch,
                    dropped,
                    items,
                })
            }
            SimQuery::WarningHistory { generation, from_index } => {
                let index = if generation == Some(self.generation) { from_index } else { 0 };
                serde_json::to_string(&self.warnings.journal(self.generation, index))
            }
            SimQuery::PlaybackDensity { from_us, to_us, bins } => {
                if from_us > to_us || !(1..=2000).contains(&bins) {
                    return Err(CommandError::new(
                        "command.invalid_argument",
                        "invalid density range or bin count",
                    ));
                }
                serde_json::to_string(&self.timeline.density(
                    recording_timeline,
                    self.warnings.timeline(),
                    from_us,
                    to_us,
                    bins,
                ))
            }
        };
        result.map_err(|error| CommandError::new("query.encode", error.to_string()))
    }

    /// Starts reading a board; returns its pipeline slot (`None` for an invalid board id).
    pub fn attach(&mut self, board_id: &str, generation: u32) -> Option<u8> {
        let (board, slot) = slot_of(board_id)?;
        if let Some(track) =
            self.boards.iter_mut().find(|t| t.slot == slot && t.generation == Some(generation))
        {
            // The replayed machine track is current, but the new ingest decoder
            // still needs the firmware format and an authoritative keyframe.
            if !self.is_replay {
                track.wait_for_rejoin();
            }
            self.pending.entry(slot).or_default().push(ReturnOp::RequestHello);
            return Some(slot);
        }
        self.cancel_live_step();
        self.remove_board(slot);
        self.boards.push(BoardTrack::new(board, slot, generation, self.machine.is_some()));
        self.pending.insert(slot, vec![ReturnOp::RequestHello]);
        self.publish.mark_dirty();
        Some(slot)
    }

    /// Stops reading a board; returns its slot.
    pub fn detach(&mut self, board_id: &str) -> Option<u8> {
        let (_, slot) = slot_of(board_id)?;
        self.cancel_live_step();
        let removed = self.remove_board(slot);
        self.pending.remove(&slot);
        self.publish.mark_dirty();
        removed.then_some(slot)
    }

    fn remove_board(&mut self, slot: u8) -> bool {
        let Some(index) = self.boards.iter().position(|track| track.slot == slot) else {
            return false;
        };
        let track = self.boards.remove(index);
        let total = self.detached_drops.entry(slot).or_default();
        *total = total.saturating_add(track.dropped);
        true
    }

    /// Handles one ingest item.
    pub fn on_item(&mut self, item: PipelineItem) {
        match item {
            PipelineItem::Events(events) => {
                self.counters.batches += 1;
                for event in &events {
                    if !self.is_replay {
                        self.timeline.record(event);
                    }
                    self.warnings.set_time(event.time.0);
                    self.on_event(event);
                }
                // The journal item is the unit of replay and checkpoint: nothing stays held across it.
                self.flush_cuts();
            }
            PipelineItem::Warning(w) => self.warn(w),
            PipelineItem::Generation { board, generation, ended: None } => {
                if let Some(index) = self.track_index(board) {
                    if self.boards[index].generation.is_none_or(|current| generation > current) {
                        self.restart_board(index, generation);
                    }
                }
            }
            PipelineItem::Generation { .. } | PipelineItem::Checkpoint(_) | PipelineItem::EndOfStream => {}
        }
    }

    /// The record source is quiet: boards that sent `Hello` complete their declarations.
    pub fn on_idle(&mut self) {
        for index in 0..self.boards.len() {
            if self.boards[index].ready_when_idle() {
                self.complete(index);
            }
        }
    }

    fn track_index(&self, slot: u8) -> Option<usize> {
        self.boards.iter().position(|t| t.slot == slot)
    }

    fn restart_board(&mut self, index: usize, generation: u32) {
        let is_restart = self.boards[index].generation.is_some();
        self.cancel_live_step();
        self.boards[index].restart(generation);
        let restarted = self.boards[index].slot;
        self.unread_inputs.retain(|(slot, _), _| *slot != restarted);
        if let Some(ops) = self.pending.get_mut(&self.boards[index].slot) {
            ops.retain(|op| matches!(op, ReturnOp::RequestHello));
        }
        let board = self.boards[index].board.as_str().to_owned();
        let warning = Warning {
            code: warning::SESSION_BOARD_RESTARTED.into(),
            severity: severity_of(warning::SESSION_BOARD_RESTARTED),
            subject: Some(board.clone()),
            message: format!("record generation {generation} started; position follows the next full state"),
        };
        push_contextual_warning(
            &mut self.warnings,
            &mut self.counters,
            self.logger.as_ref(),
            warning,
            warning::WarningContext { board_id: Some(board), ..Default::default() },
            true,
        );
        if is_restart && !self.is_replay {
            match self.restart_policy {
                RestartPolicy::Keep => {}
                RestartPolicy::Reset => {
                    if let Err(error) = self.host.reset_active() {
                        self.warn(Warning {
                            code: warning::SESSION_BOARD_RESTARTED.into(),
                            severity: severity_of(warning::SESSION_BOARD_RESTARTED),
                            subject: None,
                            message: format!("the workpiece could not be reset: {}", error.message),
                        });
                    }
                }
                RestartPolicy::Ask => self.restart_answer_required = true,
            }
        }
        self.publish.mark_dirty();
    }

    fn on_event(&mut self, event: &BenchEvent) {
        let Some(index) = self.track_index(event.board) else { return };
        if self.boards[index].generation.is_some_and(|current| event.generation < current) {
            return;
        }
        if self.boards[index].generation != Some(event.generation) {
            self.restart_board(index, event.generation);
        }
        if self.probe_results.observe(event) {
            self.publish.mark_dirty();
        }
        let was_rejoining = self.boards[index].is_rejoining();
        let (admit, overflow) = self.boards[index].admit(event);
        if overflow > 0 {
            let board = self.boards[index].board.as_str().to_owned();
            self.warn(Warning {
                code: warning::INGEST_OVERFLOW.into(),
                severity: severity_of(warning::INGEST_OVERFLOW),
                subject: Some(board),
                message: format!(
                    "more than {} records before the declarations completed; the oldest were dropped and the \
                     interval is uncertain",
                    crate::boards::MAX_BUFFERED
                ),
            });
        }
        match admit {
            Admit::Apply => self.apply(index, event),
            Admit::CompleteThenApply => {
                self.complete(index);
                self.apply(index, event);
            }
            Admit::Held => {}
        }
        if was_rejoining && !self.boards[index].is_rejoining() {
            self.reassert_board_inputs(index);
        }
    }

    fn reassert_board_inputs(&mut self, index: usize) {
        let Self { machine, boards, pending, warnings, counters, segments, logger, .. } = self;
        let Some(machine) = machine else { return };
        for output in machine.reassert_inputs(&boards[index].board) {
            dispatch(output, pending, warnings, counters, segments, logger.as_ref(), None);
        }
        self.publish.mark_dirty();
    }

    fn apply(&mut self, index: usize, event: &BenchEvent) {
        self.counters.events += 1;
        let Self { machine, boards, pending, warnings, counters, segments, logger, setup, .. } = self;
        let Some(machine) = machine else { return };
        self.source_event = event.position();
        for out in machine.apply(&boards[index].board, event) {
            if setup
                .as_ref()
                .is_some_and(|setup| endstops::queue_edge(boards, &setup.definition, out, self.source_event))
            {
                counters.overrides += 1;
                continue;
            }
            dispatch(out, pending, warnings, counters, segments, logger.as_ref(), self.source_event);
        }
        if let BenchEventKind::PaceReport { held: true, limit, .. } = event.kind {
            if boards[index].homing_cycle.is_some() {
                machine.confirm_endstop_pose(limit);
            }
            let confirmed = endstops::write_confirmed(
                &mut boards[index],
                pending,
                machine.state(),
                limit.0,
                event.position(),
            );
            for edge in confirmed {
                if let Some(result) = endstops::result_for(machine, &boards[index], edge) {
                    self.probe_results.push(result, None);
                }
            }
        }
        // Probes first: a contact sees the part as it stood before this event's cuts (spec 05 5.10.3), which
        // includes every earlier cut: a run held back for coalescing goes into the part first.
        if !self.probes.is_empty() {
            self.flush_cuts();
        }
        self.update_probes(event.time);
        self.run_processes();
        self.source_event = None;
    }

    /// Runs the closed segments through the processes (edits and their warnings).
    fn run_processes(&mut self) {
        if self.segments.is_empty() {
            return;
        }
        let version = self.host.version();
        let batch = std::mem::take(&mut self.segments);
        for segment in &batch {
            self.path.record(segment);
            if let Some(w) = self.host.unknown_tool_warning(segment) {
                push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), w);
            }
        }
        // Runs of collinear cuts continue across events (held in the dispatcher) until a segment does not
        // continue them, a probe is active, or `flush_cuts` runs at the end of the journal item; never while a
        // probe may touch the part.
        let (warnings, facts) = self.host.on_segments_live(&batch, !self.probes.is_empty());
        self.after_processes(warnings, &facts, version);
    }

    /// Applies the coalescing run the dispatcher holds back, so the workpiece is complete.
    pub(crate) fn flush_cuts(&mut self) {
        if !self.host.has_held() {
            return;
        }
        let version = self.host.version();
        let (warnings, facts) = self.host.flush_held();
        self.after_processes(warnings, &facts, version);
    }

    fn after_processes(
        &mut self,
        warnings: Vec<Warning>,
        facts: &[bench_processes::fdm::spool::FilamentRemaining],
        version: u64,
    ) {
        for w in warnings {
            push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), w);
        }
        // Latched until the spool is replaced: a retraction after the runout does not bring filament back.
        for fact in facts.iter().filter(|f| f.remaining_mm <= f.runout_mm) {
            self.drive_runout(&fact.extruder, true, fact.at);
        }
        if self.host.take_pause() {
            self.paused = true;
            self.publish.mark_dirty();
        }
        if self.host.version() != version {
            self.publish.mark_dirty();
        }
    }

    /// Drives the extruder's filament sensor input, when the machine has one.
    fn drive_runout(&mut self, extruder: &str, runout: bool, at: SimTime) {
        let Self { machine, pending, warnings, counters, segments, logger, .. } = self;
        let Some(machine) = machine else { return };
        for out in machine.set_filament_runout(extruder, runout, at) {
            dispatch(out, pending, warnings, counters, segments, logger.as_ref(), self.source_event);
        }
    }

    /// Closes the open motion segment (end of a replayed recording) and runs it through the processes.
    pub fn flush_motion(&mut self) {
        let Self { machine, pending, warnings, counters, segments, logger, .. } = self;
        let Some(machine) = machine else { return };
        for out in machine.flush_motion() {
            dispatch(out, pending, warnings, counters, segments, logger.as_ref(), self.source_event);
        }
        self.run_processes();
        self.flush_cuts();
    }

    fn complete(&mut self, index: usize) {
        let buffered = self.boards[index].buffered() as u64;
        let held = self.boards[index].complete();
        self.publish.mark_dirty();
        let Self { machine, boards, pending, warnings, counters, segments, logger, initial_motion, .. } =
            self;
        let Some(machine) = machine else { return };
        let track = &mut boards[index];
        let generation = track.generation.unwrap_or_default();
        let before = counters.overrides;
        let outputs = match initial_motion.take() {
            Some(baseline) => {
                machine.on_generation_restored(&track.board, generation, &track.declarations, &baseline)
            }
            None => machine.on_generation(&track.board, generation, &track.declarations),
        };
        for out in outputs {
            dispatch(out, pending, warnings, counters, segments, logger.as_ref(), self.source_event);
        }
        let declared: Vec<_> = track.declarations.actuators.iter().map(|a| a.actuator).collect();
        let findings = bench_config::check_declared_actuators(machine.definition(), &track.board, &declared);
        track.declarations_compatible = findings.is_empty();
        self.flow_sampled_ms = None;
        for finding in findings {
            let w = Warning {
                code: warning::SESSION_CONFIG_INCOMPATIBLE.into(),
                severity: severity_of(warning::SESSION_CONFIG_INCOMPATIBLE),
                subject: Some(track.board.as_str().to_owned()),
                message: format!("{}: {}", finding.code, finding.message),
            };
            push_warning(warnings, counters, logger.as_ref(), w);
        }
        logger.log(LogEvent::BoardDeclared {
            board_id: track.board.as_str().to_owned(),
            generation,
            actuators: track.declarations.actuators.len() as u32,
            pins: track.declarations.pins.len() as u32,
            overrides: (counters.overrides - before) as u32,
            buffered,
        });
        for event in held.iter().filter(|e| !matches!(e.kind, BenchEventKind::Hello { .. })) {
            self.apply(index, event);
        }
        self.run_processes();
    }

    fn warn(&mut self, w: Warning) {
        push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), w);
    }
}
