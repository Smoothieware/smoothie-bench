//! The running boards and machine sessions (spec 06 sections 6.6.2 and 6.8, spec 13 section 13.3). Starting a
//! board creates its machine's live session when there is none; the session stays when the board stops.
use crate::board_store::BoardStore;
use crate::bridge::BoardChange;
use crate::definition_library::DefinitionLibrary;
use crate::firmware_status::firmware_status;
use crate::http::recordings;
use crate::http::session::{SessionHandle, SessionRegistry, COMMAND_TIMEOUT};
use crate::live::{self, LiveSession, Source};
use crate::live_board::{fleet_root, prepare_card, recording_context, LiveBoard, FIRST_GENERATION};
use crate::recording_store::RecordingStore;
use crate::simulators::{discard_journal, BoardLink};
use bench_boards::card_images as sd_images;
use bench_boards::ports::{validate_ports, PortContext};
use bench_config::board_api::{BoardState, PortIssueCode};
use bench_config::check::{check_compatibility, BoardInputs, BootedHashes, ConfigInput};
use bench_config::finding::FindingSeverity;
use bench_config::smoothie::{
    check_module_policy, read_board_files, utc_fields, BoardFolder, ConfigDocument, FileState,
};
use bench_config::{BoardDefinition, MachineDefinition, SdBacking};
use bench_types::firmware::FirmwareState;
use bench_types::snapshot::{BoardDeclarationsView, BoardPhase};
use bench_types::{BenchLogger, BoardId, LogEvent};
use bench_wire::ipc::MainToSim;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use std::time::SystemTime;
mod part;

mod replay;
pub(crate) use replay::{StartReplayError, MAX_REPLAYS};

/// The executables a runtime starts.
#[derive(Debug, Clone)]
pub struct RuntimeOptions {
    /// Firmware.
    pub firmware: PathBuf,
    /// Simulator.
    pub simulator: PathBuf,
    /// Extra simulator arguments (`--stock=<file>`).
    pub simulator_args: Vec<String>,
    /// Start boards with a firmware that does not match the pin.
    pub is_unpinned_allowed: bool,
    /// Fast board executable (plan 31), started instead of the firmware when `boards.emulation` is `fast`.
    pub fastboard: PathBuf,
}

/// Why a start, stop or restart was refused.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The board's state does not allow the action.
    #[error("the board is {current:?}")]
    State {
        /// Current state.
        current: BoardState,
        /// States that allow the action.
        allowed: &'static [BoardState],
    },
    /// Another board of the machine runs.
    #[error("{0} of the same machine is running; one board per machine")]
    MultiBoard(String),
    /// A host port is taken.
    #[error("{message}")]
    PortInUse {
        /// Port.
        port: u16,
        /// Name of the owning process, when known.
        process_name: Option<String>,
        /// The running board that holds it.
        board_id: Option<String>,
        /// Holder process.
        pid: Option<u32>,
        /// Explanation.
        message: String,
    },
    /// No `config.ini` on the card.
    #[error("the card has no config.ini")]
    ConfigMissing,
    /// The module-support policy refuses the configuration.
    #[error("module {module} is not supported (config.ini line {line})")]
    ConfigRejected {
        /// Module.
        module: String,
        /// Line.
        line: usize,
    },
    /// No firmware executable.
    #[error("no firmware executable at {0}; build it with smoothie-bench-cli firmware-build")]
    FirmwareMissing(String),
    /// The executable does not match `firmware.lock`.
    #[error("the firmware at {0} does not match firmware.lock; rebuild it or allow unpinned firmware")]
    FirmwareUnpinned(String),
    /// Anything else.
    #[error("{0}")]
    Failed(String),
}

pub(crate) enum RemoveSessionError {
    Unmanaged,
    BoardsRunning(Vec<String>),
    Journal(String),
}

/// What the runtime knows about one board.
#[derive(Debug, Clone, Default)]
pub struct BoardRun {
    /// State.
    pub state: Option<BoardState>,
    /// Process id.
    pub pid: Option<u32>,
    /// `YYYY-MM-DD HH:mm:ss` (UTC).
    pub started_at: Option<String>,
    /// Restarts since the main process started.
    pub restarts: u32,
    /// Last exit.
    pub last_exit: Option<String>,
    /// Console lines of the running or last process.
    pub log: Vec<bench_boards::output::LogLine>,
    /// How the running board is emulated.
    pub emulation: Option<bench_types::firmware::BoardEmulation>,
}

/// What the firmware read when it last started.
fn hashes_on_card(folder: &BoardFolder) -> BootedHashes {
    let files = read_board_files(folder);
    BootedHashes {
        config: files.config.document().map(|d| d.source_hash),
        simulation: files.simulation.document().map(|d| d.source_hash),
    }
}

fn boot_errors(machine: &MachineDefinition, board: &BoardId, folder: &BoardFolder) -> Vec<String> {
    let files = read_board_files(folder);
    let config = match &files.config {
        FileState::Present { document, .. } => ConfigInput::Present(document),
        FileState::Missing => ConfigInput::Missing,
        FileState::Unreadable(message) => ConfigInput::Unreadable(message),
    };
    let inputs = BoardInputs {
        board_id: board,
        config,
        card_empty: files.card_empty,
        simulation: files.simulation.document(),
        config_override: files.config_override.as_deref(),
        declared: None,
        booted_hashes: None,
    };
    check_compatibility(machine, &[inputs])
        .findings
        .into_iter()
        .filter(|finding| finding.severity == FindingSeverity::Error)
        .map(|finding| format!("{}: {}", finding.code, finding.message))
        .collect()
}

struct Running {
    /// Started by an operator restart, which is `restarting` until the new firmware answers.
    is_restart: bool,
    /// Replaced when the crash policy starts the firmware again.
    booted: Arc<Mutex<BootedHashes>>,
    live: LiveBoard,
    machine_id: String,
    started_at: String,
    emulation: bench_types::firmware::BoardEmulation,
    supports_fast: bool,
}

#[derive(Default)]
struct Past {
    generation: u32,
    restarts: u32,
    last_exit: Option<String>,
    log: Vec<bench_boards::output::LogLine>,
}

#[derive(Default)]
struct Inner {
    running: BTreeMap<u8, Running>,
    past: BTreeMap<u8, Past>,
    sessions: BTreeMap<String, LiveSession>,
    replays: BTreeMap<String, LiveSession>,
}

/// The parts of the application state a start reads.
pub struct StartContext<'a> {
    /// Board definitions.
    pub boards: &'a BoardStore,
    /// Machine definitions.
    pub library: &'a DefinitionLibrary,
    /// Where new sessions are published.
    pub registry: &'a SessionRegistry,
    /// The API port.
    pub api_port: Option<u16>,
}

/// Owner of every firmware and simulator process started through the API.
pub struct FleetRuntime {
    library: Arc<crate::definition_library::DefinitionLibrary>,
    settings: Arc<crate::settings::Settings>,
    data_dir: PathBuf,
    logger: Arc<dyn BenchLogger>,
    options: Mutex<Option<RuntimeOptions>>,
    // Held across a whole start or stop: lifecycle actions run one at a time.
    inner: Mutex<Inner>,
}

const STARTABLE: &[BoardState] = &[BoardState::Stopped, BoardState::Crashed, BoardState::Failed];
const STOPPABLE: &[BoardState] =
    &[BoardState::Starting, BoardState::Running, BoardState::Restarting, BoardState::Failed];

/// `YYYY-MM-DD HH:mm:ss` (UTC).
pub(crate) fn time_text(time: SystemTime) -> String {
    let (year, month, day, hour, minute, second) = utc_fields(time);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// A live process is `starting` until the machine's simulator has the firmware's hello and declarations.
fn state_of(inner: &Inner, running: &Running) -> BoardState {
    let health = running.live.health();
    if health.is_failed {
        return BoardState::Failed;
    }
    let snapshot = inner.sessions.get(&running.machine_id).and_then(|s| s.handle.snapshots.borrow().clone());
    let is_answering = snapshot.is_some_and(|snapshot| {
        snapshot.session.boards.iter().any(|b| {
            b.board_id == running.live.board_id
                && b.generation == Some(health.generation)
                && b.phase == BoardPhase::Running
        })
    });
    if is_answering {
        BoardState::Running
    } else if running.is_restart && health.restarts == 0 {
        BoardState::Restarting
    } else {
        BoardState::Starting
    }
}
