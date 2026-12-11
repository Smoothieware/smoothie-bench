//! `GET /health` (spec 06 section 6.4): overall status and one component per simulator, from published
//! snapshots only.
use super::Shared;
use axum::extract::State;
use axum::Json;
use bench_types::api::{HealthComponent, HealthResponse, HealthStatus};
use bench_types::snapshot::SessionState;

/// `GET /health`.
pub async fn health(State(state): State<Shared>) -> Json<HealthResponse> {
    let mut status = HealthStatus::Ok;
    let components = state
        .sessions
        .list()
        .iter()
        .map(|handle| {
            let latest = handle.latest();
            let session_state = latest.as_ref().map_or(SessionState::Starting, |s| s.session.state);
            if matches!(session_state, SessionState::Failed | SessionState::Recovering) {
                status = HealthStatus::Degraded;
            }
            HealthComponent {
                kind: "simulator".into(),
                id: handle.id.clone(),
                state: session_state.as_str().into(),
                detail: latest
                    .filter(|s| !s.session.hold_causes.is_empty())
                    .map(|s| s.session.hold_causes.join(", ")),
            }
        })
        .collect();
    Json(HealthResponse {
        status,
        components,
        version: crate::VERSION.into(),
        uptime_s: state.started.elapsed().as_secs(),
    })
}
