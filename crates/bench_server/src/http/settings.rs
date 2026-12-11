//! `GET` and `PATCH /settings` (spec 06 section 6.19).
use super::error::ApiError;
use super::Shared;
use crate::settings::PatchError;
use axum::extract::State;
use axum::Json;
use bench_types::system::ServerSettingsView;
use serde_json::Value;

/// `GET /settings`.
pub async fn get(State(state): State<Shared>) -> Json<ServerSettingsView> {
    Json(state.config.settings.view())
}

/// `PATCH /settings`.
pub async fn patch(
    State(state): State<Shared>,
    Json(request): Json<Value>,
) -> Result<Json<ServerSettingsView>, ApiError> {
    state.config.settings.patch(&request).map_err(|error| match error {
        PatchError::Refused { key, code, reason } => {
            ApiError::validation(&format!("/{}", key.replace('.', "/")), code, format!("{key}: {reason}"))
        }
        PatchError::File(message) => ApiError::internal(message),
    })?;
    if request.get("pace").is_some() {
        if let Ok(command) = serde_json::from_str::<bench_types::resolution::ResolutionCommand>(
            &state.config.settings.flow_command(),
        ) {
            for handle in state.sessions.list() {
                let _ = super::resolution::send(&handle, &command).await;
            }
        }
    }
    if request.get("resolution").is_some() {
        // Running simulators take the new resolution defaults at once; one refusing does not stop the others.
        if let Ok(command) = serde_json::from_str::<bench_types::resolution::ResolutionCommand>(
            &state.config.settings.resolution_command(),
        ) {
            for handle in state.sessions.list() {
                let _ = super::resolution::send(&handle, &command).await;
            }
        }
    }
    Ok(Json(state.config.settings.view()))
}
