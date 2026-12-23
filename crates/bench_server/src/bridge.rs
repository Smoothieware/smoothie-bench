//! Connects one [`SimulatorSupervisor`] to the API (plan 03 step 3.12): a thread polls the supervisor,
//! publishes its snapshots into the session's watch channel, forwards the simulator's log events to the main
//! logger and routes session commands and their replies. API handlers never touch the supervisor.
use crate::http::session::{CommandSink, SessionHandle};
use crate::simulators::BoardLink;
use crate::simulators::{SimState, SimulatorSupervisor};
use crate::state_history::StateHistory;
use crate::tiles::TileAccess;
use bench_types::snapshot::{CommandError, ControlCommand, SessionState, Snapshot};
use bench_types::{BenchLogger, LogEvent};
use bench_wire::ipc::{BoardTimeEntry, MainToSim, SimQuery};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::{oneshot, watch};

/// Poll period of the bridge thread.
const POLL: Duration = Duration::from_millis(10);

type CommandResult = Result<(), CommandError>;
enum Reply {
    Async(oneshot::Sender<CommandResult>),
    Sync(mpsc::SyncSender<CommandResult>),
}
type QueryReply = oneshot::Sender<Result<String, CommandError>>;

enum BridgeRequest {
    Request(MainToSim, Reply),
    Query(SimQuery, QueryReply),
}

/// The command path into the bridge thread.
struct BridgeCommands(Mutex<mpsc::Sender<BridgeRequest>>);

/// A change of the boards a session's simulator reads.
#[derive(Debug)]
pub enum BoardChange {
    /// Attach (or attach again with a new generation).
    Attach(BoardLink),
    /// Detach by board id.
    Detach(String),
}

/// Sends board changes to a bridge thread; clones go to the board custody threads.
#[derive(Debug, Clone)]
pub struct BoardChanges(mpsc::Sender<(BoardChange, mpsc::Sender<bool>)>);

impl BoardChanges {
    /// Applies `change`. Detach returns true only after the simulator confirms release of the board's inputs.
    pub fn apply(&self, change: BoardChange) -> bool {
        self.apply_with_timeout(change, Duration::from_secs(10))
    }

    pub(crate) fn apply_with_timeout(&self, change: BoardChange, timeout: Duration) -> bool {
        let (done, wait) = mpsc::channel();
        self.0.send((change, done)).is_ok() && wait.recv_timeout(timeout).unwrap_or(false)
    }
}

impl CommandSink for BridgeCommands {
    fn send(&self, command: ControlCommand) -> oneshot::Receiver<Result<(), CommandError>> {
        let (reply, answer) = oneshot::channel();
        if let Ok(tx) = self.0.lock() {
            // A stopped bridge drops `reply`: the caller sees the simulator as gone.
            let _ = tx.send(BridgeRequest::Request(MainToSim::Command(command), Reply::Async(reply)));
        }
        answer
    }

    fn query(&self, query: SimQuery) -> oneshot::Receiver<Result<String, CommandError>> {
        let (reply, answer) = oneshot::channel();
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(BridgeRequest::Query(query, reply));
        }
        answer
    }
}

/// The simulator process as the bridge thread last saw it, and a place to ask for its restart.
#[derive(Debug, Default)]
pub struct SimProcess {
    seen: Mutex<SimSeen>,
    stream: Mutex<StreamSamples>,
    history: Mutex<StateHistory>,
    metrics: Mutex<SessionMetricTotals>,
    restart_asked: AtomicBool,
}

#[derive(Debug, Default)]
pub(crate) struct SessionMetricTotals {
    pub records: BTreeMap<u8, crate::metrics::SampledTotal>,
    pub dropped: BTreeMap<u8, crate::metrics::SampledTotal>,
    pub held_ms: BTreeMap<bench_types::resolution::FlowCause, crate::metrics::SampledTotal>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct StreamSamples {
    pub current: Vec<BoardTimeEntry>,
    pub previous: Vec<BoardTimeEntry>,
}

/// What the supervisor reported.
#[derive(Debug, Clone, Default)]
pub struct SimSeen {
    /// Process id.
    pub pid: Option<u32>,
    /// Starts after the first.
    pub restarts: u32,
    /// When it was last started.
    pub started_at: Option<std::time::SystemTime>,
    /// How the last one ended.
    pub last_exit: Option<String>,
    /// The supervisor gave up on it.
    pub is_failed: bool,
}

impl SimProcess {
    /// The last report.
    #[must_use]
    pub fn seen(&self) -> SimSeen {
        self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub(crate) fn stream_samples(&self) -> StreamSamples {
        self.stream.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub(crate) fn history(&self) -> std::sync::MutexGuard<'_, StateHistory> {
        self.history.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn metrics(&self) -> std::sync::MutexGuard<'_, SessionMetricTotals> {
        self.metrics.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Asks the bridge thread to restart the simulator.
    pub fn ask_restart(&self) {
        self.restart_asked.store(true, Ordering::Relaxed);
    }

    fn publish(&self, supervisor: &mut SimulatorSupervisor) {
        if let Some((start, sample)) = supervisor.take_metrics() {
            let mut metrics = self.metrics();
            for (slot, count) in sample.records {
                metrics.records.entry(slot).or_default().update(start, count);
            }
            for (slot, count) in sample.dropped {
                metrics.dropped.entry(slot).or_default().update(start, count);
            }
            for (cause, duration_ms) in sample.held_ms {
                metrics.held_ms.entry(cause).or_default().update(start, duration_ms);
            }
        }
        if let Some(current) = supervisor.take_board_times() {
            let mut stream = self.stream.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            stream.previous = std::mem::replace(&mut stream.current, current);
        }
        let next = SimSeen {
            pid: supervisor.pid(),
            restarts: supervisor.starts.saturating_sub(1),
            started_at: supervisor.started_at,
            last_exit: supervisor.last_exit.clone(),
            is_failed: matches!(supervisor.state, SimState::BuildMismatch | SimState::Unavailable(_)),
        };
        *self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = next;
    }
}

/// Republishes the last snapshot with its session marked as recovering.
fn show_recovering(snapshots: &watch::Sender<Option<Arc<Snapshot>>>) {
    let last = snapshots.borrow().clone();
    if let Some(last) = last {
        let mut recovering = Snapshot::clone(&last);
        recovering.session.state = SessionState::Recovering;
        // The UI drops a snapshot that is not newer than the one it has.
        recovering.snapshot_id += 1;
        snapshots.send_replace(Some(Arc::new(recovering)));
    }
}

/// A running bridge.
pub struct Bridge {
    /// Attaches and detaches boards.
    pub boards: BoardChanges,
    commands: mpsc::Sender<BridgeRequest>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<SimulatorSupervisor>>,
}

impl Bridge {
    /// Starts the bridge thread for `supervisor`; returns it with the session handle to register.
    #[must_use]
    pub fn spawn(
        mut supervisor: SimulatorSupervisor,
        session_id: &str,
        machine_id: &str,
        board_ids: Vec<String>,
        logger: Arc<dyn BenchLogger>,
    ) -> (Self, SessionHandle) {
        let (snapshot_tx, snapshot_rx) = watch::channel::<Option<Arc<Snapshot>>>(None);
        let (command_tx, command_rx) = mpsc::channel::<BridgeRequest>();
        let stop = Arc::new(AtomicBool::new(false));
        let tiles = Arc::new(TileAccess::default());
        let access = Arc::clone(&tiles);
        let process = Arc::new(SimProcess::default());
        process.publish(&mut supervisor);
        let seen = Arc::clone(&process);
        let handle = SessionHandle {
            id: session_id.into(),
            machine_id: machine_id.into(),
            board_ids,
            is_replay: false,
            pid: supervisor.pid(),
            process,
            snapshots: snapshot_rx,
            commands: Arc::new(BridgeCommands(Mutex::new(command_tx.clone()))),
            closing: None,
            tiles,
        };
        let flag = Arc::clone(&stop);
        let (board_tx, board_rx) = mpsc::channel::<(BoardChange, mpsc::Sender<bool>)>();
        let thread = std::thread::spawn(move || {
            let mut pending: BTreeMap<u64, Reply> = BTreeMap::new();
            let mut queries: BTreeMap<u64, QueryReply> = BTreeMap::new();
            let mut detaching = BTreeMap::<u64, (String, mpsc::Sender<bool>)>::new();
            let mut starts = supervisor.starts;
            while !flag.load(Ordering::Relaxed) {
                queries.retain(|&request_id, reply| {
                    if reply.is_closed() {
                        let _ = supervisor.send_request(&MainToSim::CancelInspection { request_id });
                        false
                    } else {
                        true
                    }
                });
                while let Ok(request) = command_rx.try_recv() {
                    match request {
                        BridgeRequest::Request(request, reply) => {
                            if let Some(id) = supervisor.send_request(&request) {
                                pending.insert(id, reply);
                            }
                        }
                        BridgeRequest::Query(query, reply) => {
                            if !reply.is_closed() {
                                if let Some(id) = supervisor.send_query(query) {
                                    queries.insert(id, reply);
                                }
                            }
                        }
                    }
                }
                while let Ok((change, done)) = board_rx.try_recv() {
                    match change {
                        BoardChange::Attach(link) => {
                            supervisor.attach(link);
                            let _ = done.send(true);
                        }
                        BoardChange::Detach(board_id) => {
                            if let Some(request) = supervisor.detach(&board_id) {
                                detaching.insert(request, (board_id, done));
                            } else {
                                let _ = done.send(false);
                            }
                        }
                    }
                }
                let restart_asked = seen.restart_asked.swap(false, Ordering::Relaxed);
                // Restarting blocks until the new simulator answers, so the last state is shown as recovering first.
                if restart_asked || supervisor.has_exited() {
                    show_recovering(&snapshot_tx);
                }
                if restart_asked {
                    supervisor.restart();
                }
                supervisor.check();
                seen.publish(&mut supervisor);
                if supervisor.starts != starts {
                    // A restarted simulator never answers its predecessor's requests.
                    starts = supervisor.starts;
                    pending.clear();
                    queries.clear();
                    detaching.clear();
                    access.simulator_restarted();
                }
                // Announcements first: a batch only names tiles that are already in the store.
                let (stores, batches) = supervisor.take_workpiece_messages();
                for (announcement, fds) in stores {
                    if let Err(reason) = access.announce(&announcement, &fds) {
                        logger.log(LogEvent::Decision {
                            topic: "tile_store".into(),
                            chosen: "drop the tile store view until the next full announcement".into(),
                            because: reason,
                        });
                    }
                }
                for batch in batches {
                    access.journal_batch(batch);
                }
                if let Some(snapshot) = supervisor.take_snapshot() {
                    seen.history().push(&snapshot);
                    snapshot_tx.send_replace(Some(Arc::from(snapshot)));
                }
                for json in supervisor.take_logs() {
                    if let Ok(event) = serde_json::from_str::<LogEvent>(&json) {
                        logger.log(event);
                    }
                }
                for (request_id, reply) in supervisor.take_replies() {
                    if let Some(answer) = pending.remove(&request_id) {
                        match answer {
                            Reply::Async(answer) => {
                                let _ = answer.send(reply.result);
                            }
                            Reply::Sync(answer) => {
                                let _ = answer.send(reply.result);
                            }
                        }
                    } else if let Some((board, answer)) = detaching.remove(&request_id) {
                        let applied = reply.result.is_ok();
                        if let Err(error) = reply.result {
                            logger.log(LogEvent::Decision {
                                topic: "board.input_release".into(),
                                chosen: format!("stop {board} with input release unconfirmed"),
                                because: error.message,
                            });
                        }
                        let _ = answer.send(applied);
                    }
                }
                for (request_id, reply) in supervisor.take_query_replies() {
                    if let Some(answer) = queries.remove(&request_id) {
                        let _ = answer.send(reply);
                    }
                }
                queries.retain(|_, answer| !answer.is_closed());
                std::thread::sleep(POLL);
            }
            supervisor
        });
        (Self { boards: BoardChanges(board_tx), commands: command_tx, stop, thread: Some(thread) }, handle)
    }

    /// Sends a lifecycle command and waits for its acknowledgement on the caller's thread.
    pub(crate) fn request_sync(&self, request: MainToSim, timeout: Duration) -> Result<(), String> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.commands
            .send(BridgeRequest::Request(request, Reply::Sync(reply)))
            .map_err(|error| error.to_string())?;
        answer.recv_timeout(timeout).map_err(|error| error.to_string())?.map_err(|error| error.message)
    }

    /// Stops the thread and returns the supervisor (to shut the simulator down).
    pub fn stop(mut self) -> Option<SimulatorSupervisor> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().and_then(|t| t.join().ok())
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
