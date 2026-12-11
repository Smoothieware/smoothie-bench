//! Supervision of one machine simulator (plan 13 AB-14): spawn with a control descriptor, handshake, hand over the
//! boards' record channels with `SCM_RIGHTS`, restart on death (main keeps its copies of the channels, so no board
//! is lost), crash policy with the `board.simulator_crash_loop` warning, and last-seen board times. Plan 03 step
//! 3.11: the machine definition goes to the simulator in `Configure`; snapshots, forwarded log events and
//! command replies are collected by [`SimulatorSupervisor::check`].
use bench_types::snapshot::{CommandError, ControlCommand, Snapshot};
use bench_types::warning::BOARD_SIMULATOR_CRASH_LOOP;
use bench_wire::channel::{ControlChannel, Received};
use bench_wire::ipc::{
    build_id, BoardTimeEntry, CommandReply, ConfigureSim, JournalBatch, MainToSim, QueryData, QueryReply,
    SimQuery, SimToMain, SimulatorMetrics, TileStoreAnnounce, MAX_QUERY_BYTES,
};
use bench_wire::sbrec::BoardContext;
use bench_workpiece::shm::map::{create_memfd, seal_size};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::FileExt;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// State of a simulator as main sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimState {
    /// Handshake done; the child's pid.
    Ready(u32),
    /// Child said its build id differs; stopped and not restarted.
    BuildMismatch,
    /// Crash loop: not restarted; carries the warning code.
    Unavailable(&'static str),
    /// Stopped on request.
    Stopped,
}

/// A board whose record channel the simulator reads.
#[derive(Debug, Clone)]
pub struct BoardLink {
    /// Board id.
    pub board_id: String,
    /// Firmware generation.
    pub generation: u32,
    /// Main's end of the record channel (stays owned by main; a copy goes to the simulator).
    pub fd: RawFd,
    /// Compatibility errors for this firmware generation's boot configuration.
    pub boot_errors: Vec<String>,
    /// Files captured at firmware launch, retained for same-generation simulator recovery.
    pub recording_context: Option<Arc<BoardContext>>,
}

impl BoardLink {
    fn send(&self, channel: &ControlChannel) -> Result<(), String> {
        let mut fds = vec![self.fd];
        let file = self
            .recording_context
            .as_deref()
            .map(|context| {
                let body = serde_json::to_vec(context).map_err(|error| error.to_string())?;
                let fd = create_memfd("smoothie-bench-board-context", body.len())
                    .map_err(|error| error.to_string())?;
                seal_size(&fd).map_err(|error| error.to_string())?;
                let file = File::from(fd);
                file.write_all_at(&body, 0).map_err(|error| error.to_string())?;
                Ok::<_, String>(file)
            })
            .transpose()?;
        if let Some(file) = &file {
            fds.push(file.as_raw_fd());
        }
        channel.send(2, &self.attach_message(), &fds).map_err(|error| error.to_string())
    }

    fn attach_message(&self) -> MainToSim {
        MainToSim::AttachBoard {
            board_id: self.board_id.clone(),
            board_generation: self.generation,
            boot_errors: self.boot_errors.clone(),
        }
    }
}

/// One simulator child.
pub struct SimulatorSupervisor {
    binary: String,
    machine_id: String,
    data_dir: String,
    definition_json: String,
    boards: Vec<BoardLink>,
    extra_args: Vec<String>,
    child: Option<Child>,
    channel: Option<ControlChannel>,
    crashes: Vec<Instant>,
    max_restarts: usize,
    window: Duration,
    /// Current state.
    pub state: SimState,
    /// Times the child was started.
    pub starts: u32,
    /// When the child was last started.
    pub started_at: Option<SystemTime>,
    /// How the last child ended.
    pub last_exit: Option<String>,
    /// Latest `BoardTime` entries.
    pub board_times: Vec<BoardTimeEntry>,
    board_times_updated: bool,
    metrics: Option<(u32, SimulatorMetrics)>,
    next_request: u64,
    snapshot: Option<Box<Snapshot>>,
    logs: Vec<String>,
    replies: Vec<(u64, CommandReply)>,
    query_replies: Vec<(u64, Result<String, CommandError>)>,
    stores: Vec<(TileStoreAnnounce, Vec<RawFd>)>,
    batches: Vec<JournalBatch>,
}

/// Most forwarded log lines kept between two [`SimulatorSupervisor::take_logs`] calls.
const MAX_PENDING_LOGS: usize = 10_000;
/// How long a started simulator has to say hello, ms.
const HANDSHAKE_WAIT_MS: i32 = 20_000;

impl SimulatorSupervisor {
    /// Starts the simulator for `machine_id` without a machine model (it reads and paces `boards` only).
    ///
    /// # Errors
    /// Returns the spawn error text.
    pub fn start(
        binary: &str,
        machine_id: &str,
        data_dir: &str,
        boards: Vec<BoardLink>,
        max_restarts: usize,
        window: Duration,
    ) -> Result<Self, String> {
        Self::start_with_definition(binary, machine_id, data_dir, String::new(), boards, max_restarts, window)
    }

    /// Starts the simulator for `machine_id` with `definition_json` (a `bench_config::SimulatorSetup` as JSON,
    /// sent again after every restart) and attaches `boards`.
    ///
    /// # Errors
    /// Returns the spawn error text.
    pub fn start_with_definition(
        binary: &str,
        machine_id: &str,
        data_dir: &str,
        definition_json: String,
        boards: Vec<BoardLink>,
        max_restarts: usize,
        window: Duration,
    ) -> Result<Self, String> {
        Self::start_with_args(
            binary,
            machine_id,
            data_dir,
            definition_json,
            boards,
            max_restarts,
            window,
            Vec::new(),
        )
    }

    /// As [`Self::start_with_definition`], with extra command-line arguments for the simulator executable (such
    /// as `--replay=<file>`), passed again on every restart.
    ///
    /// # Errors
    /// Returns the spawn error text.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_args(
        binary: &str,
        machine_id: &str,
        data_dir: &str,
        definition_json: String,
        boards: Vec<BoardLink>,
        max_restarts: usize,
        window: Duration,
        extra_args: Vec<String>,
    ) -> Result<Self, String> {
        Self::start_with_journal(
            binary,
            machine_id,
            data_dir,
            definition_json,
            boards,
            max_restarts,
            window,
            extra_args,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_with_journal(
        binary: &str,
        machine_id: &str,
        data_dir: &str,
        definition_json: String,
        boards: Vec<BoardLink>,
        max_restarts: usize,
        window: Duration,
        extra_args: Vec<String>,
        recover: bool,
    ) -> Result<Self, String> {
        let mut me = Self {
            binary: binary.into(),
            machine_id: machine_id.into(),
            data_dir: data_dir.into(),
            definition_json,
            boards,
            extra_args,
            child: None,
            channel: None,
            crashes: Vec::new(),
            max_restarts,
            window,
            state: SimState::Stopped,
            starts: 0,
            started_at: None,
            last_exit: None,
            board_times: Vec::new(),
            board_times_updated: false,
            metrics: None,
            next_request: 100,
            snapshot: None,
            logs: Vec::new(),
            replies: Vec::new(),
            query_replies: Vec::new(),
            stores: Vec::new(),
            batches: Vec::new(),
        };
        if !recover && !data_dir.is_empty() {
            discard_journal(std::path::Path::new(data_dir), machine_id)?;
        }
        me.spawn()?;
        Ok(me)
    }

    fn spawn(&mut self) -> Result<(), String> {
        self.board_times.clear();
        self.board_times_updated = true;
        let (mine, theirs) = ControlChannel::pair().map_err(|e| format!("control socketpair: {e}"))?;
        let child = {
            let _spawn = bench_boards::child::spawn_guard();
            let fd = theirs.make_inheritable();
            let child =
                Command::new(&self.binary).arg(format!("--control-fd={fd}")).args(&self.extra_args).spawn();
            drop(theirs);
            child.map_err(|e| format!("{}: {e}", self.binary))?
        };
        self.starts += 1;
        self.started_at = Some(SystemTime::now());
        self.child = Some(child);
        // Generous because a loaded host can take seconds to start a process; a child that dies ends the wait at once.
        match mine.recv::<SimToMain>(HANDSHAKE_WAIT_MS) {
            Received::Message { message: SimToMain::Hello(hello), .. } if hello.build_id == build_id() => {
                self.state = SimState::Ready(hello.pid);
            }
            Received::Message { message: SimToMain::Hello(_), .. } => {
                self.kill_child();
                self.state = SimState::BuildMismatch;
                return Ok(());
            }
            _ => {
                self.kill_child();
                return Err("simulator did not complete the handshake".into());
            }
        }
        let configure = ConfigureSim {
            machine_id: self.machine_id.clone(),
            generation: self.starts,
            definition_json: self.definition_json.clone(),
            data_dir: self.data_dir.clone(),
        };
        mine.send(1, &MainToSim::Configure(configure), &[]).map_err(|e| e.to_string())?;
        for board in &self.boards {
            board.send(&mine)?;
        }
        self.channel = Some(mine);
        Ok(())
    }

    fn kill_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// True when the child has exited and the next [`Self::check`] will replace it.
    pub(crate) fn has_exited(&mut self) -> bool {
        !matches!(self.state, SimState::Stopped | SimState::BuildMismatch | SimState::Unavailable(_))
            && self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(Some(_))))
    }

    /// Reads pending messages (board times, snapshots, log events, command replies) and applies the crash
    /// policy; call periodically.
    pub fn check(&mut self) -> &SimState {
        if let Some(channel) = &self.channel {
            while let Received::Message { header, message, fds } = channel.recv::<SimToMain>(0) {
                match message {
                    SimToMain::QueryReply(reply) => {
                        self.query_replies.push((header.request_id, read_query_reply(reply, fds)));
                    }
                    SimToMain::BoardTime(entries) => {
                        self.board_times = entries;
                        self.board_times_updated = true;
                    }
                    SimToMain::Metrics(metrics) => self.metrics = Some((self.starts, metrics)),
                    SimToMain::Snapshot(snapshot) => self.snapshot = Some(snapshot),
                    SimToMain::Log(json) if self.logs.len() < MAX_PENDING_LOGS => self.logs.push(json),
                    SimToMain::CommandReply(reply) => self.replies.push((header.request_id, reply)),
                    SimToMain::TileStore(store) => self.stores.push((store, fds)),
                    SimToMain::JournalBatch(batch) => self.batches.push(batch),
                    _ => {}
                }
            }
        }
        if matches!(self.state, SimState::Stopped | SimState::BuildMismatch | SimState::Unavailable(_)) {
            return &self.state;
        }
        let status = self.child.as_mut().and_then(|c| c.try_wait().ok().flatten());
        if self.child.is_some() && status.is_none() {
            return &self.state;
        }
        if let Some(status) = status {
            self.last_exit = Some(status.to_string());
        }
        self.child = None;
        self.channel = None;
        // A snapshot the dead process left behind must not replace the recovering state.
        self.snapshot = None;
        let now = Instant::now();
        self.crashes.retain(|t| now.duration_since(*t) < self.window);
        self.crashes.push(now);
        if self.crashes.len() > self.max_restarts || self.spawn().is_err() {
            self.state = SimState::Unavailable(BOARD_SIMULATOR_CRASH_LOOP);
        }
        &self.state
    }

    pub(crate) fn take_board_times(&mut self) -> Option<Vec<BoardTimeEntry>> {
        std::mem::take(&mut self.board_times_updated).then(|| std::mem::take(&mut self.board_times))
    }

    pub(crate) fn take_metrics(&mut self) -> Option<(u32, SimulatorMetrics)> {
        self.metrics.take()
    }

    /// Stops the child and starts it again at once, forgiving earlier crashes; also revives a given-up one.
    pub fn restart(&mut self) {
        if self.child.is_some() {
            self.last_exit = Some("restart requested".into());
        }
        self.kill_child();
        self.channel = None;
        self.crashes.clear();
        if self.spawn().is_err() {
            self.state = SimState::Unavailable(BOARD_SIMULATOR_CRASH_LOOP);
        }
    }

    /// Hands a board's record channel to the simulator, now and after every simulator restart.
    pub fn attach(&mut self, link: BoardLink) {
        self.boards.retain(|b| b.board_id != link.board_id);
        if let Some(channel) = &self.channel {
            // A failed send means the child is gone; the restart attaches the stored link.
            let _ = link.send(channel);
        }
        self.boards.push(link);
    }

    /// Takes a board away and returns the request to await before closing the board process.
    pub fn detach(&mut self, board_id: &str) -> Option<u64> {
        self.boards.retain(|b| b.board_id != board_id);
        self.send_request(&MainToSim::DetachBoard { board_id: board_id.into() })
    }

    /// Sends a session command; returns the request id its [`CommandReply`] will carry, or `None` when no
    /// simulator is connected.
    pub fn send_command(&mut self, command: ControlCommand) -> Option<u64> {
        self.send_request(&MainToSim::Command(command))
    }

    pub(crate) fn send_query(&mut self, query: SimQuery) -> Option<u64> {
        self.send_request(&MainToSim::Query(query))
    }

    pub(crate) fn send_request(&mut self, request: &MainToSim) -> Option<u64> {
        let channel = self.channel.as_ref()?;
        self.next_request += 1;
        channel.send(self.next_request, request, &[]).ok()?;
        Some(self.next_request)
    }

    pub(crate) fn take_query_replies(&mut self) -> Vec<(u64, Result<String, CommandError>)> {
        std::mem::take(&mut self.query_replies)
    }

    /// The newest snapshot received since the last call.
    pub fn take_snapshot(&mut self) -> Option<Box<Snapshot>> {
        self.snapshot.take()
    }

    /// Log events (JSON) forwarded by the simulator since the last call.
    pub fn take_logs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }

    /// Command replies with their request ids, since the last call.
    pub fn take_replies(&mut self) -> Vec<(u64, CommandReply)> {
        std::mem::take(&mut self.replies)
    }

    /// Tile store announcements with their received descriptors (the caller owns and closes them), and the
    /// journal batches, in arrival order within each list.
    pub fn take_workpiece_messages(&mut self) -> (Vec<(TileStoreAnnounce, Vec<RawFd>)>, Vec<JournalBatch>) {
        (std::mem::take(&mut self.stores), std::mem::take(&mut self.batches))
    }

    /// Pid of the running child.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Orderly shutdown; true when the child said `Exiting` before the deadline.
    pub fn shutdown(&mut self, deadline_ms: u32) -> bool {
        let clean = crate::supervise::shutdown_child(
            &mut self.child,
            self.channel.as_ref(),
            &MainToSim::Shutdown { deadline_ms },
            |message: &SimToMain| matches!(message, SimToMain::Exiting { .. }),
            deadline_ms,
        );
        self.channel = None;
        self.state = SimState::Stopped;
        clean
    }
}

impl Drop for SimulatorSupervisor {
    fn drop(&mut self) {
        self.kill_child();
    }
}

pub(crate) fn discard_journal(data_dir: &std::path::Path, machine_id: &str) -> Result<(), String> {
    let directory = data_dir.join("journals").join(machine_id);
    for name in ["checkpoint-final.sbck", "checkpoint-final.sbck.new", "session.sbsj"] {
        let path = directory.join(name);
        if let Err(error) = std::fs::remove_file(&path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("{}: {error}", path.display()));
            }
        }
    }
    Ok(())
}

#[allow(unsafe_code)]
fn read_query_reply(reply: QueryReply, fds: Vec<RawFd>) -> Result<String, CommandError> {
    let files: Vec<File> = fds
        .into_iter()
        // SAFETY: the control channel transfers ownership of each received descriptor.
        .map(|fd| unsafe { File::from_raw_fd(fd) })
        .collect();
    match (reply.result?, files.as_slice()) {
        (QueryData::Inline(json), []) => Ok(json),
        (QueryData::File { bytes }, [file]) if bytes as usize <= MAX_QUERY_BYTES => {
            let length = file.metadata().map_err(query_transfer_error)?.len();
            if length != u64::from(bytes) {
                return Err(query_transfer_error("invalid query file length"));
            }
            let mut json = vec![0; bytes as usize];
            file.read_exact_at(&mut json, 0).map_err(query_transfer_error)?;
            String::from_utf8(json).map_err(query_transfer_error)
        }
        _ => Err(query_transfer_error("invalid query response descriptors or size")),
    }
}

fn query_transfer_error(error: impl std::fmt::Display) -> CommandError {
    CommandError::new("query.transfer", error.to_string())
}
