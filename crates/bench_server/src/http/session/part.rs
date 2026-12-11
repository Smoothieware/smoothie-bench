//! Part of `session`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) fn validate_speed(speed: PlaybackSpeed) -> Result<Option<f64>, ApiError> {
    match speed {
        PlaybackSpeed::Unpaced(_) => Ok(None),
        PlaybackSpeed::Multiple(rate) if (MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED).contains(&rate) => {
            Ok(Some(rate))
        }
        PlaybackSpeed::Multiple(_) => Err(ApiError::validation(
            "/speed",
            "out_of_range",
            format!("speed must be between {MIN_PLAYBACK_SPEED} and {MAX_PLAYBACK_SPEED}"),
        )),
    }
}

/// `POST /sessions/{id}/reset`: body optional, `{ "keep_workpieces": false }`.
pub async fn reset(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let handle = session(&state, &id)?;
    let request: ResetRequest = optional_body(&body)?;
    let command = if request.keep_workpieces {
        ControlCommand::ResetSession { keep_workpieces: true }
    } else {
        ControlCommand::ResetSessionAndStock
    };
    accepted(&handle, command).await
}

/// `POST /sessions/{id}/keep_workpiece`: answers the `ask` board restart policy.
pub async fn keep_workpiece(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let handle = session(&state, &id)?;
    accepted(&handle, ControlCommand::KeepWorkpiece).await
}

/// `POST /sessions/{id}/reload_definition`.
pub async fn reload_definition(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let handle = session(&state, &id)?;
    if handle.is_replay {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "session_state_conflict",
            "replay uses the definition selected when it was created",
        ));
    }
    let machine_id = handle.machine_id.clone();
    let stored = tokio::task::spawn_blocking(move || state.library.read(&machine_id))
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?
        .map_err(super::super::definitions::library_error)?;
    let definition_json =
        serde_json::to_string(&stored.definition).map_err(|error| ApiError::internal(error.to_string()))?;
    accepted(&handle, ControlCommand::ApplyDefinition { definition_json, machine_revision: stored.revision })
        .await
}

/// Body of `POST /sessions/{id}/tool`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRequest {
    /// Tool-library id; null empties the spindle.
    pub tool_id: Option<String>,
}

/// `POST /sessions/{id}/tool`: a hand tool change.
pub async fn load_tool(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<ToolRequest>,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let handle = session(&state, &id)?;
    accepted(&handle, ControlCommand::LoadTool { tool: request.tool_id }).await
}

/// `POST /sessions/{id}/extruders/{extruder}/spool`: a new spool (body `{}` or `{"length_mm": n}`).
pub async fn replace_spool(
    State(state): State<Shared>,
    Path((id, extruder)): Path<(String, String)>,
    body: Bytes,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let handle = session(&state, &id)?;
    let request: SpoolRequest = optional_body(&body)?;
    accepted(&handle, ControlCommand::ReplaceSpool { extruder, length_mm: request.length_mm }).await
}

pub(super) async fn accepted(
    handle: &SessionHandle,
    command: ControlCommand,
) -> Result<(StatusCode, Json<CommandAccepted>), ApiError> {
    let name = command.name().to_owned();
    run(handle, command).await?;
    Ok((StatusCode::ACCEPTED, Json(CommandAccepted { session_id: handle.id.clone(), command: name })))
}
