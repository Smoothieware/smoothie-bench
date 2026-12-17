//! Start, stop, restart and the firmware console (spec 06 sections 6.6.2 and 6.7).
use super::boards::{parse, store_error, view};
use super::error::ApiError;
use super::Shared;
use crate::firmware_status::firmware_status;
use crate::runtime::{StartContext, StartError};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_boards::output::LogLine;
use bench_config::board_api::{FirmwareLogLine, FirmwareLogPage};
use bench_config::BoardDefinition;
use bench_types::firmware::FirmwareView;
use serde::Deserialize;
use serde_json::json;

fn start_error(error: &StartError) -> ApiError {
    let conflict = |code| ApiError::new(StatusCode::CONFLICT, code, error.to_string());
    match error {
        StartError::State { current, allowed } => {
            conflict("board_state_conflict").with_details(json!({ "current": current, "allowed": allowed }))
        }
        StartError::MultiBoard(_) => conflict("multi_board_unsupported"),
        StartError::PortInUse { port, pid, process_name, board_id, .. } => {
            let owner = match (board_id, pid) {
                (Some(board_id), _) => json!({ "board_id": board_id }),
                (None, Some(pid)) => json!({ "pid": pid, "process_name": process_name }),
                (None, None) => serde_json::Value::Null,
            };
            conflict("port_in_use").with_details(json!({ "port": port, "owner": owner }))
        }
        StartError::ConfigMissing => conflict("config_missing"),
        StartError::ConfigRejected { module, line } => {
            conflict("config_rejected").with_details(json!({ "module": module, "line": line }))
        }
        StartError::FirmwareMissing(_) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "firmware_missing", error.to_string())
        }
        StartError::FirmwareUnpinned(_) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "firmware_unpinned", error.to_string())
        }
        StartError::Failed(_) => ApiError::internal(error.to_string()),
    }
}

#[derive(Clone, Copy)]
enum Action {
    Start,
    Stop,
    Restart,
}

/// Runs a lifecycle action off the async workers (a start waits for the processes).
async fn act(state: Shared, id: String, action: Action) -> Result<Response, ApiError> {
    let board = parse(&id)?;
    let definition: BoardDefinition = state.boards.read(&board).map_err(|e| store_error(&e))?;
    let (shared, wanted) = (Shared::clone(&state), definition.clone());
    let done = tokio::task::spawn_blocking(move || {
        // Card jobs take the same lock: a start never reads a card that is being replaced.
        let _lock = shared.boards.lock();
        let context = StartContext {
            boards: &shared.boards,
            library: &shared.library,
            registry: &shared.sessions,
            api_port: shared.config.api_port,
        };
        match action {
            Action::Start => shared.runtime.start(&context, &wanted),
            Action::Stop => shared.runtime.stop(&wanted.board_id),
            Action::Restart => shared.runtime.restart(&context, &wanted),
        }
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    done.map_err(|e| start_error(&e))?;
    Ok((StatusCode::ACCEPTED, Json(view(&state, definition))).into_response())
}

/// `POST /boards/{id}/start`.
pub async fn start(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    act(state, id, Action::Start).await
}

/// `POST /boards/{id}/stop`.
pub async fn stop(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    act(state, id, Action::Stop).await
}

/// `POST /boards/{id}/restart`.
pub async fn restart(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    act(state, id, Action::Restart).await
}

/// Query of the firmware log.
#[derive(Debug, Deserialize)]
pub struct LogQuery {
    /// Most lines returned (default 200).
    lines: Option<usize>,
    /// Only lines after this one.
    since_seq: Option<u64>,
}

/// `GET /boards/{id}/firmware_log`.
pub async fn firmware_log(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<LogQuery>,
) -> Result<Json<FirmwareLogPage>, ApiError> {
    let board = parse(&id)?;
    state.boards.read(&board).map_err(|e| store_error(&e))?;
    let log = state.runtime.status(&board).log;
    Ok(Json(log_page(log, query.since_seq.unwrap_or(0), query.lines.unwrap_or(200))))
}

/// The newest `limit` kept lines after `since`.
pub(super) fn log_page(log: Vec<LogLine>, since: u64, limit: usize) -> FirmwareLogPage {
    let dropped_before_seq = log.first().map_or(0, |line| line.seq);
    // Count first so the newer lines are moved once, without an intermediate vector.
    let skip = log.iter().filter(|line| line.seq > since).count().saturating_sub(limit);
    let items = log
        .into_iter()
        .filter(|line| line.seq > since)
        .skip(skip)
        .map(|line| {
            let (y, mo, d, h, mi, s) = bench_config::smoothie::utc_fields(line.at);
            FirmwareLogLine {
                seq: line.seq,
                at: format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"),
                stream: "stderr".into(),
                text: line.text,
                is_truncated: line.is_truncated,
            }
        })
        .collect();
    FirmwareLogPage { items, dropped_before_seq }
}

/// `GET /firmware`.
pub async fn firmware(State(state): State<Shared>) -> Result<Json<FirmwareView>, ApiError> {
    let options = state.runtime.options();
    tokio::task::spawn_blocking(move || {
        let (path, is_allowed) =
            options.map_or_else(Default::default, |o| (o.firmware, o.is_unpinned_allowed));
        Json(firmware_status(&path, is_allowed))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))
}
