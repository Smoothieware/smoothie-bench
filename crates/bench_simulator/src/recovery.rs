//! Journal recording and crash recovery of a machine session (spec 01 1.10, plan 04 WP-36): the control loop
//! records inputs through a [`Recorder`]. Recovery replays a compatible journal through [`apply`] with
//! grants suppressed, rebuilding the machine and stock before appending after the journal's intact part.
//! A live session recreated with a newer setup replays its stock under the original definitions, then
//! records and loads the replacement setup. Replay sessions retain strict setup matching.
use crate::replay_source::ReplaySource;
use crate::run::Simulation;
use crate::session_state::{self, definition_hash, previous_path, state_path};
use crate::session_journal::{
    checkpoint_path, journal_path, periodic_gap, periodic_path, read_checkpoint, read_items_with_ends, JournalItem,
    SessionJournal,
};
use bench_ingest::pipeline::PipelineItem;
use bench_types::snapshot::{CommandError, ControlCommand};
use bench_types::{BenchLogger, LogEvent};
use bench_wire::ipc::ConfigureSim;
use std::path::Path;
use std::time::{Duration, Instant};

/// How often a live session writes its state file.
const STATE_EVERY: Duration = Duration::from_secs(10);

/// What a recovery replayed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Items replayed (0: a new session).
    pub items: usize,
    /// Record events replayed.
    pub events: usize,
    /// The journal held the end-of-replay flush.
    pub flushed: bool,
}

/// The journal of the running session (absent without a writable data folder).
#[derive(Debug, Default)]
pub struct Recorder {
    journal: Option<SessionJournal>,
    failure: Option<String>,
    state_saved: Option<Instant>,
}

impl Recorder {
    /// Applies a `Configure`: recovers from the journal under `data_dir` when it belongs to the same session,
    /// otherwise configures `sim` and starts a new journal. An empty or unwritable `data_dir` runs without a
    /// journal (logged as a decision).
    pub fn configure(
        sim: &mut Simulation,
        logger: &dyn BenchLogger,
        configuration: &ConfigureSim,
        journal_id: Option<&str>,
        replay: Option<&ReplaySource>,
    ) -> Result<(Self, Recovered), CommandError> {
        let ConfigureSim { data_dir, machine_id, generation, definition_json } = configuration;
        let configure = JournalItem::Configure {
            machine_id: machine_id.clone(),
            definition_json: definition_json.clone(),
        };
        if data_dir.is_empty() {
            sim.configure(machine_id, *generation, definition_json);
            return Ok((Self::default(), Recovered::default()));
        }
        let path = journal_path(Path::new(data_dir), journal_id.unwrap_or(machine_id));
        let (items, ends, valid_len) = read_items_with_ends(&path);
        let mut recovered = Recovered::default();
        let last_configure = items.iter().rposition(|item| matches!(item, JournalItem::Configure { .. }));
        let matches_setup = last_configure.is_some_and(|index| {
            items[index] == configure || reload_matches_current(&items[index..], machine_id, definition_json)
        });
        let refresh_live_setup = replay.is_none()
            && !matches_setup
            && same_live_machine(items.first(), machine_id, definition_json);
        let resume = matches_setup || refresh_live_setup;
        let checkpoint = (resume && matches!(items.last(), Some(JournalItem::Flush)))
            .then(|| read_checkpoint(&path, valid_len))
            .flatten()
            .filter(|value| &value.snapshot.machine_id == machine_id);
        let mut detached = Vec::new();
        if resume {
            let restored = if replay.is_none() && matches_setup {
                restore(sim, logger, &path, configuration, &ends)
            } else {
                0
            };
            for item in &items[..restored] {
                recovered.items += 1;
                match item {
                    JournalItem::Events(events) => recovered.events += events.len(),
                    JournalItem::Flush => recovered.flushed = true,
                    _ => {}
                }
            }
            for item in items.into_iter().skip(restored) {
                recovered.items += 1;
                if let (JournalItem::Command(ControlCommand::Seek { sim_time_us }), Some(source)) =
                    (&item, replay)
                {
                    let position = source.seek(sim, *sim_time_us)?;
                    recovered.events = position.total() - position.remaining();
                    recovered.flushed = position.remaining() == 0;
                    continue;
                }
                if let (JournalItem::Attach { board_id, .. }, Some(source)) = (&item, replay) {
                    if board_id == &source.board_id() {
                        source.apply_initial_motion(sim);
                    }
                }
                match &item {
                    JournalItem::Events(events) => recovered.events += events.len(),
                    JournalItem::Flush => recovered.flushed = true,
                    _ => {}
                }
                apply(sim, item, *generation);
            }
            sim.timeline().close_interrupted_holds();
            if refresh_live_setup {
                // This is a new attachment lifecycle. Historical firmware is never migrated to a new setup.
                for board in sim.board_times() {
                    sim.detach(&board.board_id);
                    detached.push(JournalItem::Detach { board_id: board.board_id });
                }
                sim.configure(machine_id, *generation, definition_json);
            }
            sim.discard_pending();
            if let Some(lost) = periodic_gap(&path, valid_len) {
                logger.log(LogEvent::Decision {
                    topic: "simulator.recovery".into(),
                    chosen: format!("continued from the intact journal prefix, {lost} bytes short"),
                    because: "the periodic checkpoint recorded a longer durable journal than was found"
                        .into(),
                });
            }
            logger.log(LogEvent::Decision {
                topic: "simulator.recovery".into(),
                chosen: format!(
                    "recovered {} journal items ({} events), {restored} of them from the state file",
                    recovered.items, recovered.events
                ),
                because: checkpoint.as_ref().map_or_else(
                    || format!("{} holds this session's journal", path.display()),
                    |value| {
                        format!("{} was checkpointed at byte {}", path.display(), value.journal_next_offset)
                    },
                ),
            });
        } else {
            sim.configure(machine_id, *generation, definition_json);
        }
        if !resume {
            // A new journal can eventually reach the same byte length as an older session.
            let _ = std::fs::remove_file(checkpoint_path(&path));
            let _ = std::fs::remove_file(periodic_path(&path));
            let _ = std::fs::remove_file(state_path(&path));
            let _ = std::fs::remove_file(previous_path(&path));
        }
        let opened = SessionJournal::open(&path, if resume { valid_len } else { 0 });
        let journal = match opened {
            Ok(mut journal) => {
                let needs_configure = !matches_setup;
                if detached.iter().all(|item| journal.append(item).is_ok())
                    && (!needs_configure || journal.append(&configure).is_ok())
                {
                    Some(journal)
                } else {
                    None
                }
            }
            Err(error) => {
                logger.log(LogEvent::Decision {
                    topic: "simulator.journal".into(),
                    chosen: "run without a crash journal".into(),
                    because: format!("{}: {error}", path.display()),
                });
                None
            }
        };
        let failure =
            journal.is_none().then(|| format!("{} could not be opened for writing", path.display()));
        Ok((Self { journal, failure, state_saved: Some(Instant::now()) }, recovered))
    }

    /// Records `item` (a failed write drops the journal: a partial journal would recover a wrong state).
    pub fn record(&mut self, item: &JournalItem) {
        if let Some(journal) = &mut self.journal {
            if let Err(error) = journal.append(item) {
                self.failure = Some(format!("{}: {error}", journal.path().display()));
                self.journal = None;
            }
        }
    }

    /// Writes the state file when the last one is old enough. Call only after every recorded item has been
    /// applied to `sim`.
    pub fn save_state_if_due(&mut self, sim: &Simulation, logger: &dyn BenchLogger) {
        if self.state_saved.is_some_and(|at| at.elapsed() >= STATE_EVERY) {
            self.save_state(sim, logger);
        }
    }

    /// Writes the state file now (see [`Recorder::save_state_if_due`]).
    pub fn save_state(&mut self, sim: &Simulation, logger: &dyn BenchLogger) {
        let Some(journal) = &self.journal else { return };
        self.state_saved = Some(Instant::now());
        let (Some(setup_json), Some(state)) = (sim.setup_json(), sim.save_state()) else { return };
        let written = journal.durable_len().and_then(|offset| {
            session_state::write(journal.path(), definition_hash(&setup_json), offset, state)
        });
        if let Err(error) = written {
            logger.log(LogEvent::Decision {
                topic: "simulator.journal".into(),
                chosen: "keep running without a new state file".into(),
                because: error.to_string(),
            });
        }
    }

    /// Commits the durable journal boundary and a readback snapshot before orderly exit.
    ///
    /// # Errors
    /// The journal file could not be synchronized.
    pub fn checkpoint(&self, sim: &mut Simulation) -> std::io::Result<()> {
        if let Some(error) = &self.failure {
            return Err(std::io::Error::other(error.clone()));
        }
        self.journal.as_ref().map_or(Ok(()), |journal| {
            journal.checkpoint(sim.snapshot(std::time::Instant::now()), sim.workpiece_op_count())
        })
    }

    /// Records what the pump is about to apply: the item, or `Idle` when the source was empty.
    pub fn record_next(&mut self, item: Option<&PipelineItem>) {
        if self.journal.is_none() {
            return;
        }
        match item {
            None => self.record(&JournalItem::Idle),
            Some(PipelineItem::Events(events)) => self.record(&JournalItem::Events(events.clone())),
            Some(PipelineItem::Warning(w)) => self.record(&JournalItem::Warning(w.clone())),
            Some(PipelineItem::Generation { board, generation, ended: None }) => {
                self.record(&JournalItem::Generation { board: *board, generation: *generation });
            }
            Some(
                PipelineItem::Generation { .. } | PipelineItem::Checkpoint(_) | PipelineItem::EndOfStream,
            ) => {}
        }
    }

    /// True while a journal is being written.
    #[must_use]
    pub fn active(&self) -> bool {
        self.journal.is_some()
    }
}

/// Loads the state file into `sim` and returns how many journal items it covers (0: replay everything).
fn restore(
    sim: &mut Simulation,
    logger: &dyn BenchLogger,
    journal: &Path,
    configuration: &ConfigureSim,
    ends: &[u64],
) -> usize {
    let hash = bench_config::SimulatorSetup::from_json(&configuration.definition_json)
        .ok()
        .flatten()
        .and_then(|setup| setup.to_json().ok())
        .map_or(0, |json| definition_hash(&json));
    for path in [state_path(journal), previous_path(journal)] {
        let outcome = session_state::read(&path, hash).and_then(|saved| {
            let Some(saved) = saved else { return Ok(0) };
            let covered = ends
                .iter()
                .position(|end| *end == saved.journal_next_offset)
                .ok_or("it does not end at an intact journal item")?;
            if let Err(because) = sim.load_state(configuration.generation, &saved.state) {
                sim.rebuild_empty();
                return Err(because);
            }
            Ok(covered + 1)
        });
        match outcome {
            Ok(0) => {}
            Ok(covered) => return covered,
            Err(because) => {
                let _ = std::fs::remove_file(&path);
                logger.log(LogEvent::Decision {
                    topic: "simulator.recovery".into(),
                    chosen: "ignore a state file".into(),
                    because: because.into(),
                });
            }
        }
    }
    0
}

fn same_live_machine(first: Option<&JournalItem>, machine_id: &str, definition_json: &str) -> bool {
    let Some(JournalItem::Configure { machine_id: origin, definition_json: previous }) = first else {
        return false;
    };
    origin == machine_id
        && [previous.as_str(), definition_json].into_iter().all(|json| {
            bench_config::SimulatorSetup::from_json(json)
                .ok()
                .flatten()
                .is_some_and(|setup| setup.definition.machine_id.as_str() == machine_id)
        })
}

// A recreated live session is configured from the current library entry. Its journal may start
// with the previous entry and contain the saved definition as an accepted reload.
fn reload_matches_current(items: &[JournalItem], machine_id: &str, definition_json: &str) -> bool {
    let Some(JournalItem::Configure { machine_id: origin, definition_json: origin_json }) = items.first()
    else {
        return false;
    };
    if origin != machine_id {
        return false;
    }
    let Some(current) = bench_config::SimulatorSetup::from_json(definition_json).ok().flatten() else {
        return false;
    };
    let Some(original) = bench_config::SimulatorSetup::from_json(origin_json).ok().flatten() else {
        return false;
    };
    if current.boards != original.boards {
        return false;
    }
    let reload = items.iter().rev().find_map(|item| match item {
        JournalItem::Command(ControlCommand::ApplyDefinition { definition_json, machine_revision }) => {
            Some((definition_json, *machine_revision))
        }
        _ => None,
    });
    match reload {
        Some((json, revision)) if Some(revision) == current.machine_revision => {
            serde_json::from_str::<bench_config::MachineDefinition>(json)
                .is_ok_and(|definition| definition == current.definition)
        }
        None => original.machine_revision.is_none() && original.definition == current.definition,
        _ => false,
    }
}

/// Applies one journal item to `sim` exactly as the control loop applied it (without pacing). `generation` is
/// the current simulator generation, used for the replayed `Configure`.
pub fn apply(sim: &mut Simulation, item: JournalItem, generation: u32) {
    match item {
        JournalItem::Configure { machine_id, definition_json } => {
            sim.configure(&machine_id, generation, &definition_json);
        }
        JournalItem::Attach { board_id, generation } => {
            sim.attach(&board_id, generation);
        }
        JournalItem::Detach { board_id } => {
            sim.detach(&board_id);
        }
        JournalItem::Events(events) => sim.on_item(PipelineItem::Events(events)),
        JournalItem::Generation { board, generation } => {
            sim.on_item(PipelineItem::Generation { board, generation, ended: None });
        }
        JournalItem::Warning(w) => sim.on_item(PipelineItem::Warning(w)),
        JournalItem::Idle => sim.on_idle(),
        JournalItem::Flush => sim.flush_motion(),
        JournalItem::Hold(update) => sim.timeline().restore_hold(update),
        JournalItem::Command(command) => {
            let _ = sim.command(&command, 0);
        }
    }
}
