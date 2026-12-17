//! `GET /ws` (spec 06 section 6.17, M2 subset): JSON text frames. The client says `hello` within the hello
//! timeout (else close 4000), then subscribes to `machine_state`, `warnings`, `session_events` and
//! `workpiece_changes` topics of a session. Each connection has a bounded outbound queue; `machine_state` is latest-wins (the snapshot channel
//! coalesces), and a connection whose queue stays full, or whose socket send stays blocked, for the slow-client
//! timeout is closed with 4008 and logged.
use super::error::ApiError;
use super::session::SessionHandle;
use super::Shared;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::response::Response;
use bench_config::smoothie::files::utc_fields;
use bench_types::api::{close_code, ClientMessage, ServerMessage, Topic, API_VERSION};
use bench_types::resolution::{FlowStatus, ResolutionCommand, ResolutionStats, ViewHint};
use bench_types::snapshot::{SessionState, Snapshot};
use bench_types::workpiece::WorkpieceChangeEntry;
use bench_types::{BoardId, LogEvent};
use bench_wire::ipc::{ProbeUpdates, SimQuery};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio::task::AbortHandle;
mod part;
use part::{connection, forward_warnings};

/// How often the connection checks its queue pressure.
const PRESSURE_TICK: Duration = Duration::from_millis(50);

/// `GET /ws`: upgrades to a WebSocket.
pub async fn upgrade(
    ws: WebSocketUpgrade,
    State(state): State<Shared>,
    peer: Option<ConnectInfo<SocketAddr>>,
) -> Response {
    let peer = peer.map_or_else(|| "unknown".to_owned(), |ConnectInfo(addr)| addr.to_string());
    let registered = SocketRegistration::new(state.sockets.clone());
    ws.on_upgrade(move |socket| async move {
        let _registered = registered;
        connection(socket, state, peer).await;
    })
}

struct SocketRegistration(tokio::sync::watch::Sender<usize>);

impl SocketRegistration {
    fn new(open: tokio::sync::watch::Sender<usize>) -> Self {
        open.send_modify(|count| *count += 1);
        Self(open)
    }
}

impl Drop for SocketRegistration {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

/// When the outbound queue was first found full (cleared by a successful enqueue).
#[derive(Default)]
struct Pressure(Mutex<Option<Instant>>);

impl Pressure {
    fn full(&self) {
        if let Ok(mut since) = self.0.lock() {
            since.get_or_insert_with(Instant::now);
        }
    }
    fn relieved(&self) {
        if let Ok(mut since) = self.0.lock() {
            *since = None;
        }
    }
    fn stuck_for(&self) -> Duration {
        self.0.lock().ok().and_then(|since| since.map(|t| t.elapsed())).unwrap_or_default()
    }
}

/// A producer's handle on the outbound queue.
#[derive(Clone)]
pub(super) struct Outbox {
    tx: mpsc::Sender<ServerMessage>,
    pressure: Arc<Pressure>,
    counters: Arc<crate::metrics::Counters>,
}

impl Outbox {
    pub(super) fn missed(&self, topic: &'static str, count: u64) {
        self.counters.ws_dropped(topic, count);
    }

    pub(super) fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Sends an ordered event without dropping it when the outbound queue is full.
    pub(super) async fn send_ordered(&self, message: ServerMessage) -> bool {
        self.tx.send(message).await.is_ok()
    }

    /// Queues `message`; false when the connection is gone.
    pub(super) fn push(&self, message: ServerMessage) -> bool {
        match self.tx.try_send(message) {
            Ok(()) => {
                self.pressure.relieved();
                true
            }
            Err(TrySendError::Full(message)) => {
                if let Some(topic) = message_topic(&message) {
                    self.missed(topic, 1);
                }
                self.pressure.full();
                true
            }
            Err(TrySendError::Closed(_)) => false,
        }
    }
}

fn message_topic(message: &ServerMessage) -> Option<&'static str> {
    use ServerMessage::{
        BoardFilesChanged, BoardLog, BoardStatus, CompatibilityUpdated, Error, InputGap, InputState,
        JobProgress, MachineState, Pong, ProbeResult, ProcessStatus, Resolution, SessionState, Subscribed,
        Warning, Welcome, WorkpieceChanges, WorkshopChanged,
    };
    Some(match message {
        MachineState { .. } => "machine_state",
        Warning { .. } => "warnings",
        InputState { .. } | InputGap { .. } => "inputs",
        ProbeResult { .. } => "probe_results",
        SessionState { .. } => "session_events",
        WorkpieceChanges { .. } => "workpiece_changes",
        Resolution { .. } => "resolution",
        BoardStatus { .. } | BoardFilesChanged { .. } | CompatibilityUpdated { .. } => "boards",
        ProcessStatus { .. } => "processes",
        BoardLog { .. } => "board_log",
        JobProgress { .. } => "jobs",
        WorkshopChanged { .. } => "workshop",
        Welcome { .. } | Subscribed { .. } | Error { .. } | Pong { .. } => return None,
    })
}

fn server_time() -> String {
    let now = SystemTime::now();
    let (y, mo, d, h, mi, s) = utc_fields(now);
    let ms = now.duration_since(UNIX_EPOCH).map_or(0, |t| t.subsec_millis());
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}Z")
}

fn text(message: &ServerMessage) -> Message {
    Message::Text(serde_json::to_string(message).unwrap_or_default())
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let frame = Message::Close(Some(CloseFrame { code, reason: reason.into() }));
    let _ = tokio::time::timeout(Duration::from_millis(500), socket.send(frame)).await;
}

/// Waits for the client's `hello`; `Err` carries the close code and reason to use.
async fn hello(socket: &mut WebSocket, wait: Duration) -> Result<(), (u16, &'static str)> {
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(next) = tokio::time::timeout(left, socket.recv()).await else {
            return Err((close_code::HELLO_TIMEOUT, "hello_timeout"));
        };
        match next {
            Some(Ok(Message::Text(text))) => {
                return match serde_json::from_str::<ClientMessage>(&text) {
                    Ok(ClientMessage::Hello { api_version, .. }) if api_version == API_VERSION => Ok(()),
                    Ok(ClientMessage::Hello { .. }) => {
                        Err((close_code::UNSUPPORTED_API_VERSION, "unsupported_api_version"))
                    }
                    _ => Err((close_code::BAD_MESSAGE, "hello_expected")),
                };
            }
            Some(Ok(Message::Close(_)) | Err(_)) | None => return Err((1000, "closed")),
            Some(Ok(_)) => {}
        }
    }
}

/// Per-connection bookkeeping.
struct Connection {
    state: Shared,
    id: String,
    outbox: Outbox,
    subscriptions: BTreeMap<String, Vec<AbortHandle>>,
    next_subscription: u64,
}

impl Connection {
    /// Forwards a view hint to the session's simulator (stale `seq` values are dropped).
    fn view_hint(&self, session_id: &str, hint: ViewHint) {
        if let Err(message) = hint.check() {
            self.error(None, &ApiError::new(StatusCode::BAD_REQUEST, "invalid_view_hint", message));
            return;
        }
        let Some(handle) = self.state.sessions.get(session_id) else {
            self.error(None, &ApiError::not_found("session_not_found", format!("no session {session_id:?}")));
            return;
        };
        if !self.state.view_hints.accept(session_id, &hint.client_id, hint.seq) {
            return;
        }
        let outbox = self.outbox.clone();
        let connection = self.id.clone();
        tokio::spawn(async move {
            if let Err(error) = super::resolution::send(&handle, &ResolutionCommand::ViewHint { hint }).await
            {
                outbox.push(ServerMessage::Error { id: None, error: error.body(&connection) });
            }
        });
    }

    fn error(&self, id: Option<String>, error: &ApiError) {
        self.outbox.push(ServerMessage::Error { id, error: error.body(&self.id) });
    }

    /// Handles one client text frame; `Err` closes the connection.
    fn on_text(&mut self, text: &str) -> Result<(), (u16, &'static str)> {
        let message = match serde_json::from_str::<ClientMessage>(text) {
            Ok(message) => message,
            Err(e) => {
                self.error(None, &ApiError::new(StatusCode::BAD_REQUEST, "invalid_json", e.to_string()));
                return Ok(());
            }
        };
        match message {
            ClientMessage::Hello { .. } => {}
            ClientMessage::Ping { t } => {
                self.outbox.push(ServerMessage::Pong { t });
            }
            ClientMessage::ViewHint { session_id, hint } => self.view_hint(&session_id, hint),
            ClientMessage::Unsubscribe { id } => {
                for handle in self.subscriptions.remove(&id).unwrap_or_default() {
                    handle.abort();
                }
            }
            ClientMessage::Subscribe { id, topics } => {
                if self.subscriptions.len() >= self.state.config.ws_max_subscriptions {
                    return Err((close_code::TOO_MANY_SUBSCRIPTIONS, "too_many_subscriptions"));
                }
                let mut tasks: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> =
                    Vec::new();
                for topic in topics {
                    if matches!(
                        topic,
                        Topic::Boards
                            | Topic::BoardLog { .. }
                            | Topic::Jobs
                            | Topic::Processes
                            | Topic::Workshop { .. }
                    ) {
                        if let Topic::BoardLog { board_id } = &topic {
                            let known = BoardId::parse(board_id)
                                .is_some_and(|board| self.state.boards.read(&board).is_ok());
                            if !known {
                                let error =
                                    ApiError::not_found("board_not_found", format!("no board {board_id:?}"));
                                self.error(Some(id.clone()), &error);
                                return Ok(());
                            }
                        }
                        self.next_subscription += 1;
                        let subscription_id = format!("{}s{}", self.id, self.next_subscription);
                        let state = Arc::clone(&self.state);
                        let outbox = self.outbox.clone();
                        tasks.push(Box::pin(super::ws_global::forward(
                            state,
                            topic,
                            subscription_id,
                            outbox,
                        )));
                        continue;
                    }
                    let session_id = match &topic {
                        Topic::MachineState { session_id, .. }
                        | Topic::Warnings { session_id }
                        | Topic::SessionEvents { session_id }
                        | Topic::Inputs { session_id }
                        | Topic::ProbeResults { session_id }
                        | Topic::Resolution { session_id }
                        | Topic::WorkpieceChanges { session_id, .. } => session_id.clone(),
                        Topic::Boards
                        | Topic::BoardLog { .. }
                        | Topic::Jobs
                        | Topic::Processes
                        | Topic::Workshop { .. } => continue,
                    };
                    let Some(handle) = self.state.sessions.get(&session_id) else {
                        let error =
                            ApiError::not_found("session_not_found", format!("no session {session_id:?}"));
                        self.error(Some(id.clone()), &error);
                        return Ok(());
                    };
                    self.next_subscription += 1;
                    let subscription_id = format!("{}s{}", self.id, self.next_subscription);
                    let outbox = self.outbox.clone();
                    match topic {
                        Topic::WorkpieceChanges { workpiece_id, since, .. } => tasks.push(Box::pin(
                            forward_changes(handle, workpiece_id, since, subscription_id, outbox),
                        )),
                        Topic::Inputs { .. } => {
                            tasks.push(Box::pin(super::ws_inputs::forward(handle, subscription_id, outbox)));
                        }
                        Topic::Warnings { .. } => {
                            tasks.push(Box::pin(forward_warnings(handle, subscription_id, outbox)));
                        }
                        _ => tasks.push(Box::pin(forward(handle, topic, subscription_id, outbox))),
                    }
                }
                let subscription_id = format!("{}s{}", self.id, self.next_subscription);
                if self
                    .outbox
                    .tx
                    .try_send(ServerMessage::Subscribed { id: id.clone(), subscription_id })
                    .is_err()
                {
                    return Err((close_code::SLOW_CONSUMER, "slow_consumer"));
                }
                let tasks = tasks.into_iter().map(|future| tokio::spawn(future).abort_handle()).collect();
                for old in self.subscriptions.insert(id, tasks).unwrap_or_default() {
                    old.abort();
                }
            }
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        for handle in self.subscriptions.values().flatten() {
            handle.abort();
        }
    }
}

/// Queues a workpiece's change batches: the retained journal after `since` first, then every new batch. A
/// subscriber that lags behind the broadcast gets a `reset` entry (refetch everything) instead of a gap.
async fn forward_changes(
    handle: SessionHandle,
    workpiece_id: String,
    since: Option<u64>,
    subscription_id: String,
    outbox: Outbox,
) {
    let mut batches = handle.tiles.subscribe();
    let mut seq = 0u64;
    let mut push = |epoch: u32, changes: Vec<WorkpieceChangeEntry>| {
        seq += 1;
        outbox.push(ServerMessage::WorkpieceChanges {
            subscription_id: subscription_id.clone(),
            seq,
            session_id: handle.id.clone(),
            workpiece_id: workpiece_id.clone(),
            epoch,
            changes,
        })
    };
    if let Some(since) = since {
        let journal = handle.tiles.journal(&workpiece_id, since, crate::tiles::MAX_JOURNAL_LIMIT);
        if !journal.changes.is_empty() && !push(journal.epoch, journal.changes) {
            return;
        }
    }
    loop {
        let alive = match batches.recv().await {
            Ok(batch) if batch.workpiece_id == workpiece_id => push(batch.epoch, batch.changes.clone()),
            Ok(_) => true,
            Err(broadcast::error::RecvError::Lagged(count)) => {
                let journal = handle.tiles.journal(&workpiece_id, u64::MAX, 1);
                // This broadcast multiplexes workpiece IDs. After lag the exact number belonging to
                // this subscription is unknown, but the topic-wide receiver lost these batches.
                outbox.missed("workpiece_changes", count);
                let reset = WorkpieceChangeEntry {
                    version: journal.version,
                    kind: "reset".into(),
                    tiles: Vec::new(),
                    source: "lagged".into(),
                    sim_time_us: 0,
                };
                push(journal.epoch, vec![reset])
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if !alive {
            return;
        }
    }
}

/// Follows a session's snapshot channel and queues the topic's messages.
async fn forward(handle: SessionHandle, topic: Topic, subscription_id: String, outbox: Outbox) {
    let mut snapshots = handle.snapshots.clone();
    snapshots.mark_changed();
    let mut seq = 0u64;
    let mut last_state: Option<(SessionState, bool)> = None;
    let mut probe_cursor = None;
    let mut probe_snapshot = (0, 0);
    let mut last_resolution: Option<(FlowStatus, Option<ResolutionStats>)> = None;
    let min_gap = match &topic {
        Topic::MachineState { hz: Some(hz), .. } if *hz > 0.0 => {
            Duration::from_secs_f64(1.0 / hz.min(1000.0))
        }
        Topic::Resolution { .. } => Duration::from_millis(250),
        _ => Duration::ZERO,
    };
    loop {
        if snapshots.changed().await.is_err() {
            return;
        }
        let Some(snapshot): Option<Arc<Snapshot>> = snapshots.borrow_and_update().clone() else { continue };
        let alive = match &topic {
            Topic::MachineState { .. } => {
                seq += 1;
                let message = ServerMessage::MachineState {
                    subscription_id: subscription_id.clone(),
                    seq,
                    snapshot: Box::new(snapshot.as_ref().clone()),
                };
                outbox.push(message)
            }
            Topic::ProbeResults { .. } => {
                let cursor = (snapshot.probe_result_cursor, snapshot.probe_evidence_revision);
                let reset = cursor.0 < probe_snapshot.0 || cursor.1 < probe_snapshot.1;
                probe_snapshot = cursor;
                match probe_cursor {
                    Some(previous) if reset || previous < cursor => {
                        let (since_index, after_revision) = if reset { (0, 0) } else { previous };
                        let reply = super::machine::query_sim(
                            &handle,
                            SimQuery::ProbeUpdates { since_index, after_revision },
                        )
                        .await;
                        match reply.and_then(|json| {
                            serde_json::from_str::<ProbeUpdates>(&json)
                                .map_err(|error| ApiError::internal(error.to_string()))
                        }) {
                            Ok(reply) => {
                                probe_cursor = Some((reply.next_index, reply.evidence_revision));
                                let mut next = since_index;
                                reply.items.into_iter().all(|result| {
                                    seq += result.index.saturating_sub(next) + 1;
                                    next = next.max(result.index + 1);
                                    outbox.push(ServerMessage::ProbeResult {
                                        subscription_id: subscription_id.clone(),
                                        seq,
                                        result,
                                    })
                                })
                            }
                            Err(_) => true,
                        }
                    }
                    None => {
                        probe_cursor = Some(cursor);
                        true
                    }
                    _ => true,
                }
            }
            Topic::Warnings { .. }
            | Topic::Inputs { .. }
            | Topic::WorkpieceChanges { .. }
            | Topic::Boards
            | Topic::BoardLog { .. }
            | Topic::Jobs
            | Topic::Workshop { .. }
            | Topic::Processes => return,
            Topic::Resolution { session_id } => {
                // Compare in place: clone the (possibly large) stats only when they changed.
                if last_resolution.as_ref().is_some_and(|last| last.0 == snapshot.flow && last.1 == snapshot.resolution) {
                    true
                } else {
                    let current = (snapshot.flow.clone(), snapshot.resolution.clone());
                    seq += 1;
                    let message = ServerMessage::Resolution {
                        subscription_id: subscription_id.clone(),
                        seq,
                        session_id: session_id.clone(),
                        flow: current.0.clone(),
                        stats: current.1.clone().map(Box::new),
                    };
                    last_resolution = Some(current);
                    outbox.push(message)
                }
            }
            Topic::SessionEvents { session_id } => {
                let current = (snapshot.session.state, snapshot.session.is_answer_required);
                if last_state == Some(current) {
                    true
                } else {
                    last_state = Some(current);
                    seq += 1;
                    outbox.push(ServerMessage::SessionState {
                        subscription_id: subscription_id.clone(),
                        seq,
                        session_id: session_id.clone(),
                        state: snapshot.session.state,
                        is_answer_required: snapshot.session.is_answer_required,
                    })
                }
            }
        };
        if !alive {
            return;
        }
        if !min_gap.is_zero() {
            tokio::time::sleep(min_gap).await;
        }
    }
}

/// Why a connection ended.
enum End {
    Client,
    Slow,
    Shutdown,
    Protocol(&'static str),
}
