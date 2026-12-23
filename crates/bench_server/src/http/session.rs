//! Sessions (spec 06 section 6.8, M2 subset): the registry of running simulators as the API sees them, and
//! `GET /sessions`, `GET /sessions/{id}`, `GET|POST /sessions/{id}/playback`, `POST /sessions/{id}/reset`,
//! `POST /sessions/{id}/reload_definition`; workpieces are in `workpiece.rs`. Handlers read published snapshots only; commands go to the
//! simulator through a [`CommandSink`].
use super::error::ApiError;
use super::Shared;
use crate::definition_library::is_valid_id;
use crate::runtime::{RemoveSessionError, StartReplayError, MAX_REPLAYS};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_types::api::{
    CommandAccepted, ListPage, PlaybackRequest, PlaybackSpeed, PlaybackState, PlaybackStep, ResetRequest,
    SessionLinks, SessionView, SimulatorView, SpoolRequest, UnpacedSpeed,
};
use bench_types::snapshot::{
    CommandError, ControlCommand, SessionState, Snapshot, MAX_LIVE_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED,
    MIN_PLAYBACK_SPEED,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
mod part;
use part::validate_speed;
pub use part::{keep_workpiece, load_tool, reload_definition, replace_spool, reset, ToolRequest};

/// How long a command waits for the simulator's reply.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

/// Delivers commands to a session's simulator; the receiver yields its reply.
pub trait CommandSink: Send + Sync {
    /// Sends `command`; the receiver is dropped unanswered when the simulator is gone.
    fn send(&self, command: ControlCommand) -> oneshot::Receiver<Result<(), CommandError>>;

    /// Requests a read-only result from the running simulator.
    fn query(&self, _query: bench_wire::ipc::SimQuery) -> oneshot::Receiver<Result<String, CommandError>> {
        oneshot::channel().1
    }
}

/// What the API knows about one session.
#[derive(Clone)]
pub struct SessionHandle {
    /// Session id.
    pub id: String,
    /// Machine id.
    pub machine_id: String,
    /// Boards the simulator reads.
    pub board_ids: Vec<String>,
    /// The simulator is fed a recording instead of boards.
    pub is_replay: bool,
    /// Simulator pid, when known.
    pub pid: Option<u32>,
    /// The simulator process as it is now.
    pub process: Arc<crate::bridge::SimProcess>,
    /// Latest published snapshot (`None` before the first).
    pub snapshots: watch::Receiver<Option<Arc<Snapshot>>>,
    /// Command path.
    pub commands: Arc<dyn CommandSink>,
    /// Cancellation for simulator requests received through the HTTP API.
    pub closing: Option<watch::Receiver<bool>>,
    /// Workpiece tiles and change journal.
    pub tiles: Arc<crate::tiles::TileAccess>,
}

impl SessionHandle {
    /// The latest snapshot.
    #[must_use]
    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.snapshots.borrow().clone()
    }

    fn kind(&self) -> &'static str {
        if self.is_replay {
            "replay"
        } else {
            "live"
        }
    }

    pub(super) fn process_id(&self) -> String {
        let subject = if self.is_replay { &self.id } else { &self.machine_id };
        format!("sim_{subject}")
    }

    fn view(&self) -> SessionView {
        let latest = self.latest();
        let base = format!("/api/v1/sessions/{}", self.id);
        SessionView {
            machine_revision: latest.as_ref().and_then(|snapshot| snapshot.session.machine_revision),
            id: self.id.clone(),
            kind: self.kind().into(),
            state: latest.as_ref().map_or(SessionState::Starting, |s| s.session.state),
            machine_id: self.machine_id.clone(),
            board_ids: self.board_ids.clone(),
            simulator: SimulatorView {
                process_id: self.process_id(),
                pid: self.pid,
                state: if latest.is_some() { "running" } else { "starting" }.into(),
            },
            snapshot_id: latest.map(|s| s.snapshot_id),
            links: SessionLinks {
                state: format!("{base}/state"),
                playback: format!("{base}/playback"),
                ws: "/api/v1/ws".into(),
            },
        }
    }
}

/// Running sessions by id.
#[derive(Default)]
pub struct SessionRegistry {
    inner: RwLock<RegisteredSessions>,
}

#[derive(Default)]
struct RegisteredSessions {
    sessions: BTreeMap<String, SessionHandle>,
    retired_boards: BoardMetricCounts,
}

/// Board counters live for the main process, even if a session is deleted.
#[derive(Clone, Default)]
pub(super) struct BoardMetricCounts {
    pub records: BTreeMap<u8, u64>,
    pub dropped: BTreeMap<u8, u64>,
}

impl BoardMetricCounts {
    fn add(&mut self, handle: &SessionHandle) {
        let metrics = handle.process.metrics();
        for (sum, samples) in [(&mut self.records, &metrics.records), (&mut self.dropped, &metrics.dropped)] {
            for (&slot, sample) in samples {
                let count = sum.entry(slot).or_default();
                *count = count.saturating_add(sample.total);
            }
        }
    }
}

impl SessionRegistry {
    /// Adds or replaces a session.
    #[allow(clippy::needless_pass_by_value)] // the registry takes ownership of the handle
    pub fn insert(&self, handle: SessionHandle) {
        if let Ok(mut inner) = self.inner.write() {
            let id = handle.id.clone();
            if let Some(old) = inner.sessions.insert(id, handle.clone()) {
                if !Arc::ptr_eq(&old.process, &handle.process) {
                    inner.retired_boards.add(&old);
                }
            }
        }
    }

    /// Removes a session.
    pub fn remove(&self, id: &str) {
        if let Ok(mut inner) = self.inner.write() {
            if let Some(old) = inner.sessions.remove(id) {
                inner.retired_boards.add(&old);
            }
        }
    }

    /// One session.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<SessionHandle> {
        self.inner.read().ok().and_then(|inner| inner.sessions.get(id).cloned())
    }

    /// Every session, by id.
    #[must_use]
    pub fn list(&self) -> Vec<SessionHandle> {
        self.inner.read().map(|inner| inner.sessions.values().cloned().collect()).unwrap_or_default()
    }

    pub(super) fn metric_inputs(&self) -> (BoardMetricCounts, Vec<SessionHandle>) {
        let inner = self.inner.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut boards = inner.retired_boards.clone();
        let sessions: Vec<_> = inner.sessions.values().cloned().collect();
        for handle in &sessions {
            boards.add(handle);
        }
        (boards, sessions)
    }
}

/// The session or `404 session_not_found`.
pub(super) fn session(state: &Shared, id: &str) -> Result<SessionHandle, ApiError> {
    let mut handle = state
        .sessions
        .get(id)
        .ok_or_else(|| ApiError::not_found("session_not_found", format!("no session {id:?}")))?;
    handle.closing = Some(state.closing.subscribe());
    Ok(handle)
}

/// `GET /sessions`.
pub async fn list(State(state): State<Shared>) -> Json<ListPage<SessionView>> {
    Json(ListPage {
        items: state.sessions.list().iter().map(SessionHandle::view).collect(),
        next_cursor: None,
    })
}

/// `GET /sessions/{id}`.
pub async fn get(State(state): State<Shared>, Path(id): Path<String>) -> Result<Json<SessionView>, ApiError> {
    Ok(Json(session(&state, &id)?.view()))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum CreateSession {
    Live { machine_id: String },
    Replay { recording_id: String, machine_id: Option<String>, speed: Option<PlaybackSpeed> },
}

pub(super) async fn create(
    State(state): State<Shared>,
    Json(request): Json<CreateSession>,
) -> Result<Response, ApiError> {
    let shared = state.clone();
    let (handle, created) = tokio::task::spawn_blocking(move || match request {
        CreateSession::Live { machine_id } => create_live(&shared, &machine_id),
        CreateSession::Replay { recording_id, machine_id, speed } => create_replay(
            &shared,
            &recording_id,
            machine_id.as_deref(),
            speed.unwrap_or(PlaybackSpeed::Multiple(1.0)),
        )
        .map(|handle| (handle, true)),
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))??;
    let status = if created { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(handle.view())).into_response())
}

fn create_live(state: &Shared, machine_id: &str) -> Result<(SessionHandle, bool), ApiError> {
    if !is_valid_id(machine_id) {
        return Err(ApiError::invalid_id(machine_id));
    }
    let _lock = state.boards.lock();
    state.library.read(machine_id).map_err(super::definitions::library_error)?;
    let boards = state.boards.list().map_err(|error| super::boards::store_error(&error))?;
    let boards = boards.into_iter().filter(|board| board.machine_id.as_str() == machine_id).collect();
    state.runtime.create_live(&state.sessions, machine_id, boards).map_err(ApiError::simulator_unavailable)
}

fn create_replay(
    state: &Shared,
    recording_id: &str,
    machine_id: Option<&str>,
    speed: PlaybackSpeed,
) -> Result<SessionHandle, ApiError> {
    let speed = validate_speed(speed)?;
    let path = state.recordings.existing(recording_id)?;
    let input = crate::live::ReplayInput::link(&state.config.data_dir, &path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound && !path.is_file() {
            crate::recording_store::RecordingError::NotFound(recording_id.to_owned()).into()
        } else {
            ApiError::internal(format!("cannot retain the replay input: {error}"))
        }
    })?;
    let recording = crate::recording_store::RecordingStore::read_file(&input.path, recording_id)?;
    let mut slots = recording
        .entries
        .iter()
        .filter(|entry| entry.kind == bench_wire::sbrec::entry::FROM_FIRMWARE)
        .map(|entry| entry.board);
    let slot = slots.next().unwrap_or(0);
    if slots.any(|other| other != slot) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "multi_board_unsupported",
            "replay supports one board per session",
        ));
    }
    let (definition, machine_revision) = if let Some(id) = machine_id {
        if !is_valid_id(id) {
            return Err(ApiError::invalid_id(id));
        }
        let stored = state.library.read(id).map_err(super::definitions::library_error)?;
        (stored.definition, Some(stored.revision))
    } else {
        let stored = recording.meta.definition.ok_or_else(|| {
            ApiError::validation(
                "/machine_id",
                "definition_missing",
                "this recording needs a machine definition",
            )
        })?;
        let definition = serde_json::from_value(stored).map_err(|error| {
            ApiError::validation("/recording_id", "invalid_definition", error.to_string())
        })?;
        (definition, None)
    };
    let replay = crate::live::ReplaySetup {
        input,
        definition,
        machine_revision,
        board: bench_types::BoardId::from_index(slot),
        speed,
    };
    state.runtime.create_replay(&state.sessions, replay).map_err(|error| match error {
        StartReplayError::Limit => {
            ApiError::new(StatusCode::CONFLICT, "limit_reached", "the replay session limit was reached")
                .with_details(json!({ "max_replays": MAX_REPLAYS }))
        }
        StartReplayError::Unavailable(message) => ApiError::simulator_unavailable(message),
    })
}

#[derive(Deserialize)]
pub(super) struct DeleteSession {
    #[serde(default)]
    stop_boards: bool,
    #[serde(default)]
    discard_journal: bool,
}

pub(super) async fn delete(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<DeleteSession>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    tokio::task::spawn_blocking(move || {
        let _lock = state.boards.lock();
        state.runtime.remove_session(&state.sessions, &handle, query.stop_boards, query.discard_journal)
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?
    .map_err(|error| match error {
        RemoveSessionError::BoardsRunning(boards) => ApiError::new(
            StatusCode::CONFLICT,
            "boards_running",
            "stop the session's boards before deleting it",
        )
        .with_details(json!({ "board_ids": boards })),
        RemoveSessionError::Unmanaged => ApiError::new(
            StatusCode::CONFLICT,
            "session_state_conflict",
            "the session is not owned by the fleet runtime",
        ),
        RemoveSessionError::Journal(error) => {
            ApiError::internal(format!("the session stopped but its journal could not be discarded: {error}"))
        }
    })?;
    Ok(StatusCode::NO_CONTENT)
}

fn playback(handle: &SessionHandle) -> PlaybackState {
    let latest = handle.latest();
    PlaybackState {
        mode: handle.kind().into(),
        is_paused: latest.as_ref().is_some_and(|s| s.session.is_paused),
        speed: latest.as_ref().map_or(PlaybackSpeed::Multiple(1.0), |s| {
            if s.session.is_unpaced {
                PlaybackSpeed::Unpaced(UnpacedSpeed::Max)
            } else {
                PlaybackSpeed::Multiple(s.session.playback_speed)
            }
        }),
        speed_capped: false,
        sim_time_us: latest.as_ref().map_or(0, |s| s.sim_time_us),
        max_sim_time_us: latest.as_ref().map_or(0, |s| s.session.max_sim_time_us),
        can_step: latest.as_ref().is_some_and(|s| s.session.can_step),
        can_seek: latest.as_ref().is_some_and(|s| s.session.can_seek),
        wall_to_sim_ratio: latest.as_ref().map_or(0.0, |s| s.session.wall_to_sim_ratio),
    }
}

/// `GET /sessions/{id}/playback`.
pub async fn get_playback(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<PlaybackState>, ApiError> {
    Ok(Json(playback(&session(&state, &id)?)))
}

/// Sends one command and maps the simulator's answer.
pub(super) async fn run(handle: &SessionHandle, command: ControlCommand) -> Result<(), ApiError> {
    run_within(handle, command, COMMAND_TIMEOUT).await
}

/// [`run`] for a command whose work grows with the part (a flood fill), with its own time limit.
pub(super) async fn run_within(
    handle: &SessionHandle,
    command: ControlCommand,
    limit: Duration,
) -> Result<(), ApiError> {
    let name = command.name();
    let reply = wait_within(handle, async { handle.commands.send(command).await }, limit).await?;
    match reply {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(error))) => Err(command_error(&error)),
        Ok(Err(_)) => Err(ApiError::simulator_unavailable("the simulator went away before answering")),
        Err(_) => Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "simulator_stalled",
            format!("no answer to {name} within {} s", limit.as_secs()),
        )),
    }
}

pub(super) async fn wait_for_reply<T>(
    handle: &SessionHandle,
    reply: impl std::future::Future<Output = T>,
) -> Result<Result<T, tokio::time::error::Elapsed>, ApiError> {
    wait_within(handle, reply, COMMAND_TIMEOUT).await
}

pub(super) async fn wait_within<T>(
    handle: &SessionHandle,
    reply: impl std::future::Future<Output = T>,
    limit: Duration,
) -> Result<Result<T, tokio::time::error::Elapsed>, ApiError> {
    let answer = tokio::time::timeout(limit, reply);
    let Some(mut closing) = handle.closing.clone() else { return Ok(answer.await) };
    tokio::select! {
        biased;
        _ = closing.wait_for(|closing| *closing) => {
            Err(ApiError::simulator_unavailable("the server is shutting down"))
        }
        result = answer => Ok(result),
    }
}

pub(super) fn command_error(error: &CommandError) -> ApiError {
    match error.code.as_str() {
        "command.invalid_argument" => ApiError::validation("", "out_of_range", error.message.clone()),
        "not_replay" => ApiError::new(StatusCode::CONFLICT, "not_replay", error.message.clone()),
        "not_live" => ApiError::new(StatusCode::CONFLICT, "not_live", error.message.clone()),
        "input_not_found" => ApiError::not_found("input_not_found", error.message.clone()),
        "command.reload_state" => {
            ApiError::new(StatusCode::CONFLICT, "session_state_conflict", error.message.clone())
                .with_details(json!({ "allowed": ["waiting_for_board", "held"] }))
        }
        "cause_not_overridable" => {
            ApiError::new(StatusCode::CONFLICT, "cause_not_overridable", error.message.clone())
        }
        "workpiece.not_found" => ApiError::not_found("workpiece_not_found", error.message.clone()),
        "workpiece.create_failed" => {
            ApiError::validation("", "workpiece_create_failed", error.message.clone())
        }
        _ => ApiError::new(StatusCode::CONFLICT, "session_state_conflict", error.message.clone())
            .with_details(json!({ "simulator_code": error.code })),
    }
}

/// Parses an optional JSON body (empty means the default).
fn optional_body<T: serde::de::DeserializeOwned + Default>(body: &Bytes) -> Result<T, ApiError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|e| {
        let code = if e.is_data() { "invalid_field" } else { "invalid_json" };
        ApiError::new(StatusCode::BAD_REQUEST, code, e.to_string())
    })
}

/// `POST /sessions/{id}/playback`: `{ is_paused?, speed? }`. Live sessions run at most at 1x: a larger valid
/// speed is accepted and reported as `speed_capped`.
pub async fn set_playback(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<PlaybackState>, ApiError> {
    let handle = session(&state, &id)?;
    let request: PlaybackRequest = optional_body(&body)?;
    if request.seek_sim_time_us.is_some() {
        if !handle.is_replay {
            return Err(ApiError::new(StatusCode::CONFLICT, "not_replay", "seek requires a replay session"));
        }
        if request.step.is_some() {
            return Err(ApiError::validation(
                "/step",
                "invalid_step",
                "cannot step and seek in the same request",
            ));
        }
    }
    let step = request
        .step
        .map(|step| match step {
            PlaybackStep::Events { events } if handle.is_replay && events > 0 => {
                Ok(ControlCommand::StepReplayEvents(events))
            }
            PlaybackStep::Time { sim_time_us } if handle.is_replay && sim_time_us > 0 => {
                Ok(ControlCommand::StepReplayTime(sim_time_us))
            }
            PlaybackStep::Events { events: 0 } | PlaybackStep::Time { sim_time_us: 0 } => {
                Err(ApiError::validation("/step", "out_of_range", "step must be positive"))
            }
            PlaybackStep::Events { .. } => Err(ApiError::new(
                StatusCode::CONFLICT,
                "not_replay",
                "event stepping requires a replay session",
            )),
            PlaybackStep::Time { sim_time_us } => Ok(ControlCommand::StepLiveTime(sim_time_us)),
        })
        .transpose()?;
    if step.is_some() && request.is_paused == Some(false) {
        return Err(ApiError::validation(
            "/step",
            "invalid_step",
            "cannot step and resume in the same request",
        ));
    }
    if let Some(speed) = request.speed {
        let rate = validate_speed(speed)?;
        let command = match rate {
            Some(rate) => ControlCommand::SetPlaybackSpeed(rate),
            None if handle.is_replay => ControlCommand::SetPlaybackUnpaced,
            None => ControlCommand::SetPlaybackSpeed(MAX_LIVE_PLAYBACK_SPEED),
        };
        run(&handle, command).await?;
    }
    if let Some(sim_time_us) = request.seek_sim_time_us {
        run(&handle, ControlCommand::Seek { sim_time_us }).await?;
    }
    let pause = request.is_paused.or(request.seek_sim_time_us.map(|_| true));
    match request.is_paused {
        Some(true) => run(&handle, ControlCommand::Pause).await?,
        Some(false) => run(&handle, ControlCommand::Resume).await?,
        None => {}
    }
    if let Some(command) = step {
        run(&handle, command).await?;
    }
    let mut view = playback(&handle);
    if let Some(paused) = pause {
        if paused != view.is_paused {
            view.can_step = false;
        }
        view.is_paused = paused;
    }
    if let Some(speed) = request.speed {
        view.speed_capped = !handle.is_replay
            && match speed {
                PlaybackSpeed::Multiple(rate) => rate > MAX_LIVE_PLAYBACK_SPEED,
                PlaybackSpeed::Unpaced(_) => true,
            };
        view.speed = if view.speed_capped { PlaybackSpeed::Multiple(MAX_LIVE_PLAYBACK_SPEED) } else { speed };
    }
    Ok(Json(view))
}
