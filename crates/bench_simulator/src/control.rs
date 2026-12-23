//! Control-channel mode of the simulator process (plan 13 AB-14, plan 03 step 3.11): handshake with main,
//! receive each board's record channel as a descriptor, run the simulator loop (`run::Simulation`), answer
//! commands, publish snapshots and per-board time, forward log events. M3 adds the crash journal (every input
//! is recorded before it is applied, `recovery.rs`) and the tile store (`store_pub.rs`): after each publish
//! the new store descriptors, then the cycle's `JournalBatch`, go to main.
use crate::ingest_wakeup::IngestWakeup;
use crate::playback_clock::PlaybackClock;
use crate::process_setup::Libraries;
use crate::recording_host::RecordingHost;
use crate::recovery::Recorder;
use crate::replay_source::ReplaySource;
use crate::run::{pump_items, Simulation};
use crate::session_journal::JournalItem;
use crate::sink::PipelineSink;
use crate::store_pub::StorePublisher;
use bench_ingest::pipeline::{Pipeline, PipelineConfig, PipelineItem};
use bench_ingest::return_writer::ReleaseDrain;
use bench_processes::ToolLibrary;
use bench_types::snapshot::{CommandError, ControlCommand};
use bench_types::{BenchLogger, LogEvent, LogScope, ScopeGuard};
use bench_wire::channel::MAX_DESCRIPTORS;
use bench_wire::channel::{ControlChannel, Received};
use bench_wire::ipc::{
    build_id, CommandReply, JournalBatch, MainToSim, RecoverySummary, SimHello, SimToMain, TileStoreAnnounce,
};
use bench_wire::sbrec::BoardContext;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::shm::store_writer::StoreAnnouncement;
use std::io::Read;
use std::os::fd::{FromRawFd, RawFd};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
mod inspection_worker;
mod part;
pub(crate) use part::load_libraries;
pub use part::serve;

/// Maximum idle wait between simulator turns.
const POLL_MS: i32 = 5;
/// `BoardTime` period.
const BOARD_TIME_EVERY: Duration = Duration::from_millis(250);

fn launch_context(board_id: &str, fds: impl Iterator<Item = RawFd>) -> Option<Box<BoardContext>> {
    let mut files = fds.map(|fd| {
        // SAFETY: descriptors received alongside the record socket are owned by this process.
        unsafe { std::fs::File::from_raw_fd(fd) }
    });
    let file = files.next()?;
    // Both files are capped at 1 MiB before JSON escaping on main. Close any unexpected descriptors.
    let bounded = (12 << 20) + 1024;
    let mut bytes = Vec::new();
    file.take(bounded).read_to_end(&mut bytes).ok();
    for file in files {
        drop(file);
    }
    let context = serde_json::from_slice::<BoardContext>(&bytes).ok()?;
    (context.board_id == board_id).then(|| Box::new(context))
}
/// Maximum time to wait for live firmware to acknowledge its final input commands during a requested stop.
const INPUT_RELEASE_DRAIN: Duration = Duration::from_millis(1500);
/// Best-effort deadline after losing main, when no caller remains to receive a release result.
const LOST_MAIN_DRAIN: Duration = Duration::from_millis(150);

/// Collects log events from the simulation (and the pipeline thread) for the loop to forward to main.
#[derive(Debug, Default)]
pub struct QueueLogger {
    events: Mutex<Vec<LogEvent>>,
}

impl QueueLogger {
    /// Takes the collected events.
    pub fn take(&self) -> Vec<LogEvent> {
        self.events.lock().map(|mut guard| std::mem::take(&mut *guard)).unwrap_or_default()
    }
}

impl BenchLogger for QueueLogger {
    fn log(&self, event: LogEvent) {
        if let Ok(mut guard) = self.events.lock() {
            if guard.len() < 10_000 {
                guard.push(event);
            }
        }
    }
    fn enter(&self, _scope: LogScope) -> ScopeGuard<'_> {
        ScopeGuard::new(self)
    }
    fn exit(&self) {}
}

fn hello(build: &str, machine_id: &str, generation: u32, recovered: bool) -> SimToMain {
    SimToMain::Hello(SimHello {
        pid: std::process::id(),
        build_id: build.into(),
        machine_id: machine_id.into(),
        generation,
        recovery: RecoverySummary { recovered },
    })
}

/// Sends `announcement` as `TileStore` messages of at most [`MAX_DESCRIPTORS`] descriptors each.
fn announce(channel: &ControlChannel, announcement: &StoreAnnouncement, epoch: u32) -> std::io::Result<()> {
    let mut first = true;
    let mut segments = announcement.segments.iter().peekable();
    loop {
        let mut message = TileStoreAnnounce {
            store_id: announcement.store_id,
            workpiece_epoch: epoch,
            directory: false,
            slots: false,
            segments: Vec::new(),
        };
        let mut fds = Vec::new();
        if first {
            if let Some(fd) = announcement.directory {
                message.directory = true;
                fds.push(fd);
            }
            if let Some(fd) = announcement.slots {
                message.slots = true;
                fds.push(fd);
            }
        }
        while fds.len() < MAX_DESCRIPTORS {
            let Some(&(index, fd)) = segments.next() else { break };
            message.segments.push(index);
            fds.push(fd);
        }
        channel.send(0, &SimToMain::TileStore(message), &fds)?;
        first = false;
        if segments.peek().is_none() {
            return Ok(());
        }
    }
}

/// Publishes the workpiece into the store when due, then sends the new descriptors and the change entries.
fn publish(
    channel: &ControlChannel,
    store: &mut StorePublisher,
    sim: &mut Simulation,
    logger: &dyn BenchLogger,
) {
    let host = sim.host_mut();
    let epoch = host.epoch();
    match store.publish(host.workpiece(), epoch, Instant::now(), false) {
        Ok(Some(announcement)) => {
            if !announcement.is_empty() && announce(channel, &announcement, epoch).is_err() {
                return;
            }
            if let Some((workpiece_id, epoch, changes)) = host.drain_changes() {
                let _ = channel.send(
                    0,
                    &SimToMain::JournalBatch(JournalBatch { workpiece_id, epoch, changes }),
                    &[],
                );
            }
        }
        Ok(None) => {}
        Err(error) => {
            logger.log(LogEvent::Fatal { component: "tile_store".into(), message: error.to_string() });
        }
    }
}

/// End of a replayed recording: close the open motion segment and log the result with the workpiece hash.
fn finish_replay(sim: &mut Simulation, recorder: &mut Recorder, events: usize, logger: &dyn BenchLogger) {
    recorder.record(&JournalItem::Flush);
    sim.flush_motion();
    let hash = sim.host_mut().workpiece().map_or_else(String::new, |wp| format!("{:016x}", wp.checksum()));
    logger.log(LogEvent::ReplayFinished {
        events: events as u64,
        warnings: sim.warnings_raised(),
        truncated: false,
        hash,
    });
}

fn release_board_inputs(
    pipeline: &Pipeline,
    board: &bench_wire::ipc::BoardTimeEntry,
    deadline: Instant,
    receive: impl FnMut(Duration),
) -> Result<(), CommandError> {
    let Some((_, slot)) = crate::boards::slot_of(&board.board_id) else {
        return Err(CommandError::new("input_release.invalid_board", board.board_id.as_str()));
    };
    let outcome = pipeline.release_generation_inputs(
        slot,
        board.board_generation,
        board.sim_time_us,
        deadline,
        receive,
    );
    let (code, reason) = match outcome {
        ReleaseDrain::Applied => return Ok(()),
        ReleaseDrain::Closed => {
            ("input_release.channel_closed", "the firmware channel closed before acknowledging")
        }
        ReleaseDrain::TimedOut => {
            ("input_release.timeout", "firmware did not acknowledge by the stop deadline")
        }
    };
    Err(CommandError::new(
        code,
        format!("{} generation {}: {reason}", board.board_id, board.board_generation),
    ))
}

fn consume_stop_events(
    rx: &Receiver<PipelineItem>,
    sim: &mut Simulation,
    recorder: &mut Recorder,
    wait: Duration,
) -> bool {
    let Ok(item) = rx.recv_timeout(wait) else { return false };
    recorder.record_next(Some(&item));
    sim.on_item(item);
    true
}

fn release_live_inputs(
    sim: &mut Simulation,
    recorder: &mut Recorder,
    pipeline: &Pipeline,
    rx: &Receiver<PipelineItem>,
    deadline: Instant,
) -> bool {
    let mut confirmed = true;
    for board in sim.board_times() {
        let result = release_board_inputs(pipeline, &board, deadline, |wait| {
            consume_stop_events(rx, sim, recorder, wait);
        });
        if let Err(error) = result {
            eprintln!("simulator: {}: {}", error.code, error.message);
            confirmed = false;
        }
    }
    confirmed
}

fn finish(rx: Receiver<PipelineItem>, pipeline: Pipeline, code: i32) -> i32 {
    // Dropping the receiver first unblocks a decode thread waiting on a full queue (paused loop).
    drop(rx);
    let _ = pipeline.stop();
    code
}

struct ShutdownContext<'a> {
    pipeline: &'a Pipeline,
    rx: &'a Receiver<PipelineItem>,
    is_replay: bool,
    deadline: Instant,
    started: Instant,
}

#[allow(clippy::needless_pass_by_value)] // the call takes ownership of the context
fn finalize_session(
    sim: &mut Simulation,
    recorder: &mut Recorder,
    recordings: &mut RecordingHost,
    context: ShutdownContext<'_>,
) -> (bool, bool) {
    let ShutdownContext { pipeline, rx, is_replay, deadline, started } = context;
    let confirmed = is_replay || release_live_inputs(sim, recorder, pipeline, rx, deadline);
    while Instant::now() < deadline {
        let Ok(item) = rx.try_recv() else { break };
        recorder.record_next(Some(&item));
        sim.on_item(item);
    }
    recorder.record(&JournalItem::Flush);
    sim.flush_motion();
    let mut finalized = true;
    if recordings.status().is_some() {
        if let Some(Err(error)) = recordings.command(
            &ControlCommand::StopRecording,
            pipeline,
            sim,
            is_replay,
            u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
        ) {
            eprintln!("simulator: could not finalize recording: {}", error.message);
            finalized = false;
        }
    }
    if let Err(error) = recorder.checkpoint(sim) {
        eprintln!("simulator: could not commit final checkpoint: {error}");
        finalized = false;
    }
    (confirmed, finalized)
}

/// The `--<name>=<value>` argument of the simulator executable (`--replay`, `--replay-speed`, `--stock`).
fn arg(name: &str) -> Option<String> {
    let prefix = format!("--{name}=");
    std::env::args().find_map(|a| a.strip_prefix(prefix.as_str()).map(str::to_owned))
}

/// Creates the `--stock=<json file>` workpiece of a new session (a recovered session already has its own,
/// or deleted it on purpose). The command is journaled before it is applied, like one from main.
fn create_stock(sim: &mut Simulation, recorder: &mut Recorder, logger: &dyn BenchLogger) {
    let Some(path) = arg("stock") else { return };
    let result = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}")).and_then(|json| {
        let command = ControlCommand::CreateWorkpiece(json);
        recorder.record(&JournalItem::Command(command.clone()));
        sim.command(&command, 0).map_err(|e| format!("{path}: {}", e.message))
    });
    if let Err(message) = result {
        logger.log(LogEvent::Decision {
            topic: "simulator.stock".into(),
            chosen: "start without a workpiece".into(),
            because: message,
        });
    }
}
