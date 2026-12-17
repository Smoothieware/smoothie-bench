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
    if request.get("boards").and_then(|b| b.get("emulation")).is_some() {
        restart_in_new_mode(&state).await;
    }
    Ok(Json(state.config.settings.view()))
}

/// Restarts every running board whose emulation differs from `boards.emulation` (plan 31): the switch between
/// exact and fast needs no server restart. A board that fails to restart keeps its error in its status.
async fn restart_in_new_mode(state: &Shared) {
    let shared = Shared::clone(state);
    let _ = tokio::task::spawn_blocking(move || {
        let _lock = shared.boards.lock();
        let context = crate::runtime::StartContext {
            boards: &shared.boards,
            library: &shared.library,
            registry: &shared.sessions,
            api_port: shared.config.api_port,
        };
        for board in shared.runtime.boards_in_other_mode() {
            let Ok(definition) = shared.boards.read(&board) else { continue };
            if let Err(error) = shared.runtime.restart(&context, &definition) {
                shared.logger.log(bench_types::LogEvent::Decision {
                    topic: "boards.emulation".into(),
                    chosen: format!("leave {} stopped", board.as_str()),
                    because: error.to_string(),
                });
            }
        }
    })
    .await;
}
