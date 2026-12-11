//! Starting a live machine session (plan 03 steps 3.12 and 3.14, spec 06 6.8): the machine's simulator process,
//! waiting for the boards the runtime attaches, or replaying a recording instead of a board. Used by `main`
//! (`--simulate`, `--replay`), the runtime and the end-to-end tests.
use crate::bridge::Bridge;
use crate::definition_library::DefinitionLibrary;
use crate::http::session::SessionHandle;
use crate::live_board::board_definition;
use crate::simulators::SimulatorSupervisor;
use bench_config::{BoardDefinition, SimulatorSetup};
use bench_types::BenchLogger;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Where the machine's records come from.
#[derive(Debug, Clone)]
pub enum Source {
    /// No records yet: the runtime attaches boards as they start.
    None,
    /// A recording (`.sbrec` or `.rawrec.fixture`) replayed by the simulator as board0, as fast as possible.
    Replay(PathBuf),
}

/// A started live session.
pub struct LiveSession {
    /// The thread that owns the simulator supervisor.
    pub bridge: Bridge,
    /// What the API serves.
    pub handle: SessionHandle,
    _replay_input: Option<ReplayInput>,
}

impl LiveSession {
    /// Stops the simulator (orderly, 5 s deadline).
    pub fn stop(self) {
        self.stop_with_deadline(5000);
    }

    /// Stops the simulator with the selected deadline.
    pub fn stop_with_deadline(self, deadline_ms: u32) {
        if let Some(mut supervisor) = self.bridge.stop() {
            supervisor.shutdown(deadline_ms);
        }
    }
}

/// Session id of `machine_id`'s live session (spec 06 6.8).
#[must_use]
pub fn session_id(machine_id: &str) -> String {
    format!("live_{machine_id}")
}

/// Starts `machine_id`'s simulator (definition `<data_dir>/machines/<id>.toml`) with `source` attached;
/// `simulator_args` are passed on (`--stock=<file>`, `--replay-speed=<x>`) on every start.
///
/// # Errors
/// A message naming the definition or simulator problem.
pub fn start(
    data_dir: &Path,
    machine_id: &str,
    simulator_binary: &Path,
    source: &Source,
    simulator_args: &[String],
    logger: Arc<dyn BenchLogger>,
) -> Result<LiveSession, String> {
    let boards = match source {
        Source::None => Vec::new(),
        Source::Replay(_) => vec![board_definition(machine_id, 0)],
    };
    start_with_boards(data_dir, machine_id, simulator_binary, source, boards, simulator_args, logger)
}

/// As [`start`], for a session that reads (now or later) the boards `boards`.
///
/// # Errors
/// A message naming the definition or simulator problem.
pub fn start_with_boards(
    data_dir: &Path,
    machine_id: &str,
    simulator_binary: &Path,
    source: &Source,
    boards: Vec<BoardDefinition>,
    simulator_args: &[String],
    logger: Arc<dyn BenchLogger>,
) -> Result<LiveSession, String> {
    let library = DefinitionLibrary::new(data_dir.to_path_buf());
    start_with_journal(
        data_dir,
        &library,
        machine_id,
        simulator_binary,
        source,
        boards,
        simulator_args,
        logger,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn start_with_journal(
    data_dir: &Path,
    library: &DefinitionLibrary,
    machine_id: &str,
    simulator_binary: &Path,
    source: &Source,
    boards: Vec<BoardDefinition>,
    simulator_args: &[String],
    logger: Arc<dyn BenchLogger>,
    recover: bool,
) -> Result<LiveSession, String> {
    let stored = library.read(machine_id).map_err(|error| error.to_string())?;
    let mut extra_args = simulator_args.to_vec();
    if let Source::Replay(file) = source {
        extra_args.push(format!("--replay={}", file.display()));
    }
    let board_ids: Vec<String> = boards.iter().map(|b| b.board_id.as_str().to_owned()).collect();
    let json =
        SimulatorSetup { definition: stored.definition, machine_revision: Some(stored.revision), boards }
            .to_json()?;
    let supervisor = SimulatorSupervisor::start_with_journal(
        &simulator_binary.to_string_lossy(),
        machine_id,
        &data_dir.to_string_lossy(),
        json,
        Vec::new(),
        3,
        Duration::from_mins(10),
        extra_args,
        recover,
    )?;
    let (bridge, mut handle) =
        Bridge::spawn(supervisor, &session_id(machine_id), machine_id, board_ids, logger);
    handle.is_replay = matches!(source, Source::Replay(_));
    Ok(LiveSession { bridge, handle, _replay_input: None })
}

pub(crate) struct ReplayInput {
    pub id: String,
    pub path: PathBuf,
}

impl ReplayInput {
    pub(crate) fn link(data_dir: &Path, source: &Path) -> std::io::Result<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos();
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let id = format!("replay_{nanos:x}_{serial:x}");
        let dir = std::path::absolute(data_dir.join("replay-inputs"))?;
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{id}.sbrec"));
        std::fs::hard_link(source, &path)?;
        Ok(Self { id, path })
    }
}

impl Drop for ReplayInput {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) struct ReplaySetup {
    pub input: ReplayInput,
    pub definition: bench_config::MachineDefinition,
    pub machine_revision: Option<u64>,
    pub board: bench_types::BoardId,
    pub speed: Option<f64>,
}

pub(crate) fn start_replay(
    data_dir: &Path,
    simulator_binary: &Path,
    replay: ReplaySetup,
    logger: Arc<dyn BenchLogger>,
) -> Result<LiveSession, String> {
    let machine_id = replay.definition.machine_id.as_str().to_owned();
    let session_id = &replay.input.id;
    let mut board = board_definition(&machine_id, 0);
    board.board_id = replay.board;
    let board_ids = vec![board.board_id.as_str().to_owned()];
    let json = SimulatorSetup {
        definition: replay.definition,
        machine_revision: replay.machine_revision,
        boards: vec![board],
    }
    .to_json()?;
    let extra_args = vec![
        format!("--replay={}", replay.input.path.display()),
        format!("--replay-speed={}", replay.speed.map_or_else(|| "max".into(), |rate| rate.to_string())),
        format!("--journal-id={session_id}"),
    ];
    let supervisor = SimulatorSupervisor::start_with_journal(
        &simulator_binary.to_string_lossy(),
        &machine_id,
        &data_dir.to_string_lossy(),
        json,
        Vec::new(),
        3,
        Duration::from_mins(10),
        extra_args,
        true,
    )?;
    let (bridge, mut handle) = Bridge::spawn(supervisor, session_id, &machine_id, board_ids, logger);
    handle.is_replay = true;
    Ok(LiveSession { bridge, handle, _replay_input: Some(replay.input) })
}
