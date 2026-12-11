//! Adaptive resolution (spec 06 6.14.3, spec 12 12.16, plan 12 AR-18): resolution statistics and policy,
//! pins, level requests, view hints, resample jobs and the flow commands ("Resume now", resume
//! automatically). Reads come from the latest snapshot; changes are `ControlCommand::Resolution` carrying a
//! `ResolutionCommand` as JSON text (postcard cannot carry its tagged enums).
use super::error::ApiError;
use super::session::{run, session, SessionHandle, COMMAND_TIMEOUT};
use super::Shared;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_types::resolution::{
    FlowStatus, JobState, JobView, PinRequest, PinView, ResampleRequest, ResolutionCommand,
    ResolutionPolicyPatch, ResolutionStats, ViewHint,
};
use bench_types::snapshot::ControlCommand;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn parse<T: DeserializeOwned>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|e| {
        let code = if e.is_data() { "invalid_field" } else { "invalid_json" };
        ApiError::new(StatusCode::BAD_REQUEST, code, e.to_string())
    })
}

fn stats_of(handle: &SessionHandle, wid: &str) -> Result<ResolutionStats, ApiError> {
    handle.latest().and_then(|s| s.resolution.clone()).filter(|r| r.workpiece_id == wid).ok_or_else(|| {
        ApiError::not_found("workpiece_not_found", format!("no workpiece {wid:?} in this session"))
    })
}

/// Sends a resolution command to the session's simulator.
///
/// # Errors
/// The simulator's refusal or `simulator_unavailable`.
pub async fn send(handle: &SessionHandle, command: &ResolutionCommand) -> Result<(), ApiError> {
    let json = serde_json::to_string(command).map_err(|e| ApiError::internal(e.to_string()))?;
    run(handle, ControlCommand::Resolution(json)).await
}

/// Waits for a snapshot newer than `after` and returns its resolution statistics.
async fn fresh(handle: &SessionHandle, wid: &str, after: u64) -> Result<ResolutionStats, ApiError> {
    let mut snapshots = handle.snapshots.clone();
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    loop {
        let current = snapshots.borrow_and_update().clone();
        if let Some(s) = current.filter(|s| s.snapshot_id > after) {
            return s.resolution.clone().filter(|r| r.workpiece_id == wid).ok_or_else(|| {
                ApiError::not_found("workpiece_not_found", format!("no workpiece {wid:?} in this session"))
            });
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !matches!(tokio::time::timeout(left, snapshots.changed()).await, Ok(Ok(()))) {
            return Err(ApiError::simulator_unavailable(
                "the change was accepted but no snapshot followed in time",
            ));
        }
    }
}

fn snapshot_id(handle: &SessionHandle) -> u64 {
    handle.latest().map_or(0, |s| s.snapshot_id)
}

/// `GET /sessions/{id}/workpieces/{wid}/resolution`.
pub async fn get(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<Json<ResolutionStats>, ApiError> {
    Ok(Json(stats_of(&session(&state, &id)?, &wid)?))
}

/// `PUT /sessions/{id}/workpieces/{wid}/resolution`: partial policy update; the statistics after it.
pub async fn put(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<ResolutionStats>, ApiError> {
    let handle = session(&state, &id)?;
    stats_of(&handle, &wid)?;
    let patch: ResolutionPolicyPatch = parse(&body)?;
    let after = snapshot_id(&handle);
    send(&handle, &ResolutionCommand::SetPolicy { patch }).await?;
    Ok(Json(fresh(&handle, &wid, after).await?))
}

/// Body of `POST .../pins`.
#[derive(Debug, Deserialize)]
pub struct PinBody {
    /// Pin id (generated when absent).
    #[serde(default)]
    pub pin_id: Option<String>,
    /// Region and level.
    #[serde(flatten)]
    pub request: PinRequest,
}

/// `POST /sessions/{id}/workpieces/{wid}/pins`: 201 with the pin.
pub async fn pin(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    body: Bytes,
) -> Result<(StatusCode, Json<PinView>), ApiError> {
    let handle = session(&state, &id)?;
    let k_max = stats_of(&handle, &wid)?.policy.k_max;
    let body: PinBody = parse(&body)?;
    let pin_id = body.pin_id.unwrap_or_else(|| format!("pin_{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    if pin_id.is_empty() || pin_id.len() > 64 {
        return Err(ApiError::validation("/pin_id", "invalid_id", "pin_id must be 1 to 64 characters"));
    }
    send(&handle, &ResolutionCommand::Pin { pin_id: pin_id.clone(), request: body.request.clone() }).await?;
    let request = body.request;
    Ok((
        StatusCode::CREATED,
        Json(PinView { pin_id, min: request.min, max: request.max, level: request.level.min(k_max) }),
    ))
}

/// `DELETE /sessions/{id}/workpieces/{wid}/pins/{pin_id}`: 204.
pub async fn unpin(
    State(state): State<Shared>,
    Path((id, wid, pin_id)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    stats_of(&handle, &wid)?;
    send(&handle, &ResolutionCommand::Unpin { pin_id }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Body of `POST .../request_level`.
#[derive(Debug, Deserialize)]
pub struct RequestLevelBody {
    /// Region and level.
    #[serde(flatten)]
    pub request: PinRequest,
    /// Lifetime, ms (default 2000).
    #[serde(default = "default_ttl")]
    pub ttl_ms: u64,
}

fn default_ttl() -> u64 {
    2000
}

/// `POST /sessions/{id}/workpieces/{wid}/request_level`: 202.
pub async fn request_level(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    stats_of(&handle, &wid)?;
    let body: RequestLevelBody = parse(&body)?;
    send(&handle, &ResolutionCommand::RequestLevel { request: body.request, ttl_ms: body.ttl_ms }).await?;
    Ok(StatusCode::ACCEPTED)
}

/// `POST /sessions/{id}/view_hint`: 202 (the WebSocket `view_hint` message does the same).
pub async fn view_hint(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    let hint: ViewHint = parse(&body)?;
    hint.check().map_err(|m| ApiError::new(StatusCode::BAD_REQUEST, "invalid_view_hint", m))?;
    if !state.view_hints.accept(&id, &hint.client_id, hint.seq) {
        return Ok(StatusCode::ACCEPTED);
    }
    send(&handle, &ResolutionCommand::ViewHint { hint }).await?;
    Ok(StatusCode::ACCEPTED)
}

/// `POST /sessions/{id}/workpieces/{wid}/resample`: 202 with the job (done when the rebuild returned).
pub async fn resample(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    body: Bytes,
) -> Result<(StatusCode, Json<JobView>), ApiError> {
    let handle = session(&state, &id)?;
    stats_of(&handle, &wid)?;
    let request: ResampleRequest = parse(&body)?;
    if !(request.pitch_mm.is_finite() && (0.005..=10.0).contains(&request.pitch_mm)) {
        return Err(ApiError::validation("/pitch_mm", "out_of_range", "pitch_mm must be 0.005 to 10"));
    }
    let job_id = format!("job_{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let mut job = JobView {
        board_id: None,
        job_id: job_id.clone(),
        kind: "resample".into(),
        session_id: id.clone(),
        state: JobState::Running,
        progress: 0.0,
        message: format!("rebuilding {wid} at {} mm", request.pitch_mm),
    };
    state.jobs.put(job.clone());
    let result = send(&handle, &ResolutionCommand::Resample { job_id, pitch_mm: request.pitch_mm }).await;
    match &result {
        Ok(()) => {
            job.state = JobState::Done;
            job.progress = 1.0;
        }
        Err(e) => {
            job.state = JobState::Failed;
            job.message.clone_from(&e.message);
        }
    }
    state.jobs.put(job.clone());
    result?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

/// `GET /sessions/{id}/flow`.
pub async fn flow(State(state): State<Shared>, Path(id): Path<String>) -> Result<Json<FlowStatus>, ApiError> {
    let handle = session(&state, &id)?;
    let latest = handle.latest().ok_or_else(|| ApiError::simulator_unavailable("no snapshot yet"))?;
    Ok(Json(latest.flow.clone()))
}

/// Body of `POST /sessions/{id}/flow`.
#[derive(Debug, Deserialize)]
pub struct FlowBody {
    /// `resume_now` or `set_resume_automatically`.
    pub action: String,
    /// For `set_resume_automatically`.
    #[serde(default)]
    pub on: Option<bool>,
}

/// `POST /sessions/{id}/flow`: "Resume now" or the resume-automatically toggle; the flow after it.
pub async fn flow_action(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<FlowStatus>, ApiError> {
    let handle = session(&state, &id)?;
    let body: FlowBody = parse(&body)?;
    let command = match (body.action.as_str(), body.on) {
        ("resume_now", _) => ResolutionCommand::ResumeNow,
        ("set_resume_automatically", Some(on)) => ResolutionCommand::SetResumeAutomatically { on },
        _ => {
            return Err(ApiError::validation(
                "/action",
                "invalid_field",
                "action must be resume_now, or set_resume_automatically with on",
            ))
        }
    };
    let after = snapshot_id(&handle);
    send(&handle, &command).await?;
    let mut snapshots = handle.snapshots.clone();
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    loop {
        if let Some(s) = snapshots.borrow_and_update().clone().filter(|s| s.snapshot_id > after) {
            return Ok(Json(s.flow.clone()));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !matches!(tokio::time::timeout(left, snapshots.changed()).await, Ok(Ok(()))) {
            return Err(ApiError::simulator_unavailable("no snapshot followed the flow command in time"));
        }
    }
}
