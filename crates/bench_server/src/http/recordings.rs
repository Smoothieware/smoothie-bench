//! Session recording and the recordings library (spec 06 section 6.17).
use super::error::ApiError;
use super::session::{run, session, SessionHandle};
use super::Shared;
use crate::definition_library::DefinitionLibrary;
use crate::recording_store::{RecordingError, RecordingStore, MAX_ID};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_config::smoothie::files::utc_fields;
use bench_types::api::ListPage;
use bench_types::recording::{
    RecordingAction, RecordingDetails, RecordingRequestBody, RecordingSummary, SessionRecording,
};
use bench_types::snapshot::ControlCommand;
use bench_types::LogEvent;
use bench_wire::sbrec::{BoardContext, Meta};
use futures_util::StreamExt;
use serde::Deserialize;
use std::time::SystemTime;
use tokio::io::AsyncWriteExt;

/// Largest uploaded recording.
const MAX_UPLOAD_BYTES: u64 = 4 << 30;

impl From<RecordingError> for ApiError {
    fn from(error: RecordingError) -> Self {
        match error {
            RecordingError::InvalidId(id) => Self::invalid_id(&id),
            RecordingError::NotFound(id) => {
                Self::not_found("recording_not_found", format!("no recording {id:?}"))
            }
            RecordingError::Exists(id) => {
                Self::new(StatusCode::CONFLICT, "recording_exists", format!("{id:?} already exists"))
            }
            RecordingError::Format(message) => Self::validation("/", "not_a_recording", message),
            RecordingError::Io(message) => Self::internal(message),
        }
    }
}

/// Runs file work off the async threads.
async fn blocking<T: Send + 'static>(
    state: &Shared,
    work: impl FnOnce(&Shared) -> Result<T, RecordingError> + Send + 'static,
) -> Result<T, ApiError> {
    let state = std::sync::Arc::clone(state);
    tokio::task::spawn_blocking(move || work(&state))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(ApiError::from)
}

fn now_text() -> String {
    let (y, mo, d, h, mi, s) = utc_fields(SystemTime::now());
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

fn default_name(created: &str, machine_id: &str) -> String {
    let mut name = format!("{}_{machine_id}", created.replace(' ', "_").replace(':', "-"));
    name.truncate(MAX_ID);
    name
}

fn active_name(handle: &SessionHandle) -> Option<String> {
    handle.latest().and_then(|s| s.recording.as_ref().map(|r| r.name.clone()))
}

fn refuse_active(state: &Shared, id: &str) -> Result<(), ApiError> {
    if state.sessions.list().iter().any(|h| active_name(h).as_deref() == Some(id)) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "recording_active",
            format!("{id:?} is being recorded"),
        ));
    }
    Ok(())
}

/// `GET /sessions/{id}/recording`.
pub async fn session_status(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<SessionRecording>, ApiError> {
    let status = session(&state, &id)?.latest().and_then(|s| s.recording.clone());
    Ok(Json(SessionRecording { is_active: status.is_some(), status }))
}

pub(crate) fn start_command(
    recordings: &RecordingStore,
    library: &DefinitionLibrary,
    handle: &SessionHandle,
    name: Option<String>,
) -> Result<ControlCommand, ApiError> {
    let created = now_text();
    let id = name.unwrap_or_else(|| default_name(&created, &handle.machine_id));
    let path = recordings.path(&id)?;
    recordings.folder()?;
    if path.exists() {
        return Err(RecordingError::Exists(id).into());
    }
    let stored = library.read(&handle.machine_id).ok();
    let meta = Meta {
        created,
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: handle.machine_id.clone(),
        note: String::new(),
        board_ids: handle.board_ids.clone(),
        machine_revision: stored.as_ref().map(|s| s.revision),
        definition: stored.and_then(|s| serde_json::to_value(s.definition).ok()),
        initial_state: None,
        initial_inputs: None,
        ordered_inputs: false,
        probe_pacing: None,
    };
    let boards: Vec<BoardContext> = handle
        .board_ids
        .iter()
        .map(|board_id| BoardContext { board_id: board_id.clone(), ..BoardContext::default() })
        .collect();
    let json = |e: serde_json::Error| ApiError::internal(e.to_string());
    Ok(ControlCommand::StartRecording {
        path: std::path::absolute(&path)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .display()
            .to_string(),
        meta: serde_json::to_string(&meta).map_err(json)?,
        boards: serde_json::to_string(&boards).map_err(json)?,
    })
}

/// `POST /sessions/{id}/recording`: starts, stops or marks; answers once the simulator did it. The status appears in
/// the following snapshots.
pub async fn session_record(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<RecordingRequestBody>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    let command = match request.action {
        RecordingAction::Start => start_command(&state.recordings, &state.library, &handle, request.name)?,
        RecordingAction::Stop => ControlCommand::StopRecording,
        RecordingAction::Marker => mark_command(request.label)?,
    };
    run(&handle, command).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn mark_command(label: Option<String>) -> Result<ControlCommand, ApiError> {
    let label = label.map(|text| text.trim().to_owned()).unwrap_or_default();
    if label.is_empty() || label.chars().count() > 200 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "a marker needs a label of 1 to 200 characters",
        ));
    }
    Ok(ControlCommand::MarkRecording { label })
}

/// `recorder.auto_start`: records the machine's session that has just started. A failure is logged; the session
/// runs on.
pub async fn auto_start(state: &Shared, machine_id: &str) {
    if !state.config.settings.recorder_auto_start() {
        return;
    }
    let Some(handle) = state.sessions.list().into_iter().find(|s| s.machine_id == machine_id && !s.is_replay)
    else {
        return;
    };
    let started = match start_command(&state.recordings, &state.library, &handle, None) {
        Ok(command) => run(&handle, command).await,
        Err(error) => Err(error),
    };
    if let Err(error) = started {
        state.logger.log(LogEvent::Decision {
            topic: "recorder.auto_start".into(),
            chosen: "not recording".into(),
            because: format!("{machine_id}: {}", error.message),
        });
    }
}

/// `GET /recordings`.
pub async fn list(State(state): State<Shared>) -> Result<Json<ListPage<RecordingSummary>>, ApiError> {
    let items = blocking(&state, |s| s.recordings.list()).await?;
    Ok(Json(ListPage { items, next_cursor: None }))
}

/// `GET /recordings/{id}`.
pub async fn get(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<RecordingDetails>, ApiError> {
    Ok(Json(blocking(&state, move |s| s.recordings.details(&id)).await?))
}

/// Body of a rename.
#[derive(Debug, Deserialize)]
pub struct Rename {
    name: String,
}

/// `PATCH /recordings/{id}`: `{ "name": ... }`.
pub async fn rename(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<Rename>,
) -> Result<Json<RecordingSummary>, ApiError> {
    refuse_active(&state, &id)?;
    let summary = blocking(&state, move |s| {
        if id != request.name {
            s.recordings.rename(&id, &request.name)?;
        }
        s.recordings.summary(&request.name)
    })
    .await?;
    Ok(Json(summary))
}

/// `DELETE /recordings/{id}`.
pub async fn delete(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    refuse_active(&state, &id)?;
    blocking(&state, move |s| s.recordings.delete(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn attachment(content_type: &str, file_name: &str, body: Body) -> Response {
    let disposition = format!("attachment; filename=\"{file_name}\"");
    ([(header::CONTENT_TYPE, content_type.to_owned()), (header::CONTENT_DISPOSITION, disposition)], body)
        .into_response()
}

/// `GET /recordings/{id}/download`.
pub async fn download(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let path = state.recordings.existing(&id)?;
    let file = tokio::fs::File::open(path).await.map_err(|e| ApiError::internal(e.to_string()))?;
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Ok(attachment("application/octet-stream", &format!("{id}.sbrec"), body))
}

/// `GET /recordings/{id}/events.jsonl`: one decoded `BenchEvent` per line.
pub async fn events(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let name = id.clone();
    let recording = blocking(&state, move |s| s.recordings.read(&name)).await?;
    let (lines, receiver) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::io::Error>>(8);
    // Decodes as fast as the client reads; ends when the client goes away.
    tokio::task::spawn_blocking(move || {
        bench_wire::replay::decode_each(&recording, |events| {
            let mut text = Vec::new();
            for event in events {
                if serde_json::to_writer(&mut text, event).is_err() {
                    return false;
                }
                text.push(b'\n');
            }
            lines.blocking_send(Ok(text)).is_ok()
        });
    });
    let stream = futures_util::stream::unfold(receiver, |mut r| async { r.recv().await.map(|v| (v, r)) });
    Ok(attachment("application/x-ndjson", &format!("{id}.events.jsonl"), Body::from_stream(stream)))
}

/// Query of an upload.
#[derive(Debug, Deserialize)]
pub struct Upload {
    name: String,
}

/// `POST /recordings?name=...` with the file as the body.
pub async fn upload(
    State(state): State<Shared>,
    Query(query): Query<Upload>,
    body: Body,
) -> Result<(StatusCode, Json<RecordingSummary>), ApiError> {
    let target = state.recordings.path(&query.name)?;
    state.recordings.folder()?;
    if target.exists() {
        return Err(RecordingError::Exists(query.name).into());
    }
    // A leading dot keeps the unfinished file out of the list and out of reach of ids.
    let partial = target.with_file_name(format!(".upload-{}-{}", std::process::id(), query.name));
    let received = receive(&partial, body).await;
    let name = query.name.clone();
    let staged = partial.clone();
    let result = match received {
        Ok(()) => {
            blocking(&state, move |s| {
                let data = std::fs::read(&staged).map_err(|e| RecordingError::Io(e.to_string()))?;
                bench_wire::sbrec::parse(&data).map_err(|e| RecordingError::Format(format!("{e:?}")))?;
                s.recordings.adopt(&staged, &target, &name)?;
                s.recordings.summary(&name)
            })
            .await
        }
        Err(error) => Err(error),
    };
    if result.is_err() {
        // Gone already when it was adopted.
        let _ = tokio::fs::remove_file(&partial).await;
    }
    Ok((StatusCode::CREATED, Json(result?)))
}

async fn receive(path: &std::path::Path, body: Body) -> Result<(), ApiError> {
    let io = |e: std::io::Error| ApiError::internal(e.to_string());
    let mut file = tokio::fs::File::create_new(path).await.map_err(io)?;
    let mut stream = body.into_data_stream();
    let mut total = 0_u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::validation("/", "upload", e.to_string()))?;
        total += chunk.len() as u64;
        if total > MAX_UPLOAD_BYTES {
            return Err(ApiError::validation("/", "too_large", "a recording upload is at most 4 GiB"));
        }
        file.write_all(&chunk).await.map_err(io)?;
    }
    file.flush().await.map_err(io)
}
