//! Plain HTTP handlers of the M2 API slice (plan 03 step 3.12) through tower `oneshot`: every response body is
//! parsed into the ts-rs contract type it promises, errors use the spec 06 body with the response's request id.
mod common;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_config::{machine_template, MachineDefinition};
use bench_server::http::router;
use bench_types::api::{
    ApiErrorBody, BoardFileView, CommandAccepted, HealthResponse, HealthStatus, ListPage, MachineSummary,
    PlaybackSpeed, PlaybackState, ProbePacing, SessionView, TemplateSummary,
};
use bench_types::snapshot::{ControlCommand, SessionState, Snapshot};
use common::{fixture, snapshot, Fixture};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tower::ServiceExt;

async fn call(fx: &Fixture, method: Method, uri: &str, body: &str, headers: &[(&str, &str)]) -> Response {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if !body.is_empty() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap()
}

async fn json<T: DeserializeOwned>(response: Response) -> T {
    let bytes = to_bytes(response.into_body(), 1 << 24).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&bytes)))
}

async fn get<T: DeserializeOwned>(fx: &Fixture, uri: &str) -> T {
    let response = call(fx, Method::GET, uri, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    json(response).await
}

/// Asserts an error response: status, code, and the body's request id equal to the header's.
async fn error(response: Response, status: StatusCode, code: &str) -> ApiErrorBody {
    assert_eq!(response.status(), status);
    let header_id = response.headers()["x-request-id"].to_str().unwrap().to_owned();
    let body: ApiErrorBody = json(response).await;
    assert_eq!(body.code, code, "{body:?}");
    assert_eq!(body.request_id, header_id);
    assert_eq!(body.docs, format!("/documentation/api/errors.md#{code}"));
    body
}

#[tokio::test]
async fn openapi_document_lists_the_routes() {
    let fx = fixture("openapi", |_| {});
    let response = call(&fx, Method::GET, "/api/v1/openapi.json", "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let doc: serde_json::Value = json(response).await;
    assert_eq!(doc["openapi"], "3.1.0");
    assert!(doc["paths"]["/health"]["get"].is_object());
    assert!(doc["paths"]["/boards/{id}/sd/image/attach"]["post"].is_object());
}

#[tokio::test]
async fn health_carries_version_headers_and_components() {
    let fx = fixture("health", |_| {});
    let response = call(&fx, Method::GET, "/api/v1/health", "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-bench-api-version"], "1");
    assert!(response.headers()["x-request-id"].to_str().unwrap().starts_with("req_"));
    let health: HealthResponse = json(response).await;
    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(health.version, bench_server::VERSION);
    assert_eq!(health.components.len(), 1);
    assert_eq!(
        (health.components[0].id.as_str(), health.components[0].state.as_str()),
        ("live_mill", "starting")
    );
    let mut failed = snapshot(1, 0, 0);
    failed.session.state = SessionState::Failed;
    fx.snapshots.send_replace(Some(Arc::new(failed)));
    let health: HealthResponse = get(&fx, "/api/v1/health").await;
    assert_eq!(health.status, HealthStatus::Degraded);
}

#[tokio::test]
async fn sessions_list_get_and_state() {
    let fx = fixture("sessions", |_| {});
    let page: ListPage<SessionView> = get(&fx, "/api/v1/sessions").await;
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].state, SessionState::Starting);
    assert_eq!(page.items[0].links.state, "/api/v1/sessions/live_mill/state");
    let response = call(&fx, Method::GET, "/api/v1/sessions/live_mill/state", "", &[]).await;
    error(response, StatusCode::SERVICE_UNAVAILABLE, "simulator_unavailable").await;
    fx.snapshots.send_replace(Some(Arc::new(snapshot(7, 2, 10))));
    let view: SessionView = get(&fx, "/api/v1/sessions/live_mill").await;
    assert_eq!(
        (view.state, view.snapshot_id, view.simulator.pid),
        (SessionState::Running, Some(7), Some(42))
    );
    let response = call(&fx, Method::GET, "/api/v1/sessions/live_mill/state", "", &[]).await;
    assert_eq!(response.headers()["x-snapshot-id"], "7");
    let state: Snapshot = json(response).await;
    assert_eq!(state, snapshot(7, 2, 10));
    let response = call(&fx, Method::GET, "/api/v1/sessions/nope", "", &[]).await;
    error(response, StatusCode::NOT_FOUND, "session_not_found").await;
}

#[tokio::test]
async fn probe_pacing_routes_a_valid_policy_to_the_session() {
    let fx = fixture("probe_pacing", |_| {});
    let uri = "/api/v1/sessions/live_mill/probe_pacing";
    let response = call(&fx, Method::PUT, uri, r#""lookahead""#, &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json::<ProbePacing>(response).await, ProbePacing::Lookahead);
    assert_eq!(*fx.sink.commands.lock().unwrap(), [ControlCommand::SetProbePacing(ProbePacing::Lookahead)]);

    let response = call(&fx, Method::PUT, uri, r#""other""#, &[]).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fx.sink.commands.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn playback_commands_and_validation() {
    let fx = fixture("playback", |_| {});
    fx.snapshots.send_replace(Some(Arc::new(snapshot(1, 0, 0))));
    let state: PlaybackState = get(&fx, "/api/v1/sessions/live_mill/playback").await;
    assert_eq!((state.mode.as_str(), state.is_paused, state.sim_time_us), ("live", false, 1000));
    let mut recording = fx.state.sessions.list().remove(0);
    recording.id = "replay_mill".into();
    recording.is_replay = true;
    fx.state.sessions.insert(recording);
    let view: SessionView = get(&fx, "/api/v1/sessions/replay_mill").await;
    let state: PlaybackState = get(&fx, "/api/v1/sessions/replay_mill/playback").await;
    assert_eq!((view.kind.as_str(), state.mode.as_str()), ("replay", "replay"));
    let uri = "/api/v1/sessions/live_mill/playback";
    let response = call(&fx, Method::POST, uri, r#"{"is_paused":true,"speed":4}"#, &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let state: PlaybackState = json(response).await;
    assert!(
        state.is_paused && state.speed_capped && state.speed == PlaybackSpeed::Multiple(1.0),
        "{state:?}"
    );
    assert_eq!(
        *fx.sink.commands.lock().unwrap(),
        vec![ControlCommand::SetPlaybackSpeed(4.0), ControlCommand::Pause]
    );
    let response = call(&fx, Method::POST, uri, r#"{"speed":0.01}"#, &[]).await;
    let body = error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    assert_eq!(body.details["violations"][0]["pointer"], "/speed");
    let response = call(&fx, Method::POST, uri, r#"{"paused":true}"#, &[]).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_field").await;
    let response = call(&fx, Method::POST, uri, "{", &[]).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_json").await;
    assert_eq!(fx.sink.commands.lock().unwrap().len(), 2, "rejected requests send nothing");
    let response = call(&fx, Method::POST, uri, r#"{"speed":"max"}"#, &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let playback: PlaybackState = json(response).await;
    assert_eq!(playback.speed, PlaybackSpeed::Multiple(1.0));
    assert!(playback.speed_capped);
}

#[tokio::test]
async fn reset_forwards_commands_and_reload_requires_a_saved_definition() {
    let fx = fixture("reset", |_| {});
    let response = call(&fx, Method::POST, "/api/v1/sessions/live_mill/reset", "", &[]).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let accepted: CommandAccepted = json(response).await;
    assert_eq!((accepted.session_id.as_str(), accepted.command.as_str()), ("live_mill", "reset_session"));
    let body = r#"{"keep_workpieces":true}"#;
    let response = call(&fx, Method::POST, "/api/v1/sessions/live_mill/reset", body, &[]).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let response = call(&fx, Method::POST, "/api/v1/sessions/live_mill/reload_definition", "", &[]).await;
    error(response, StatusCode::NOT_FOUND, "machine_not_found").await;
    assert_eq!(
        *fx.sink.commands.lock().unwrap(),
        vec![ControlCommand::ResetSessionAndStock, ControlCommand::ResetSession { keep_workpieces: true },]
    );
}

#[tokio::test]
async fn machines_are_listed_and_read_from_the_data_dir() {
    let fx = fixture("machines", |_| {});
    let template = machine_template("mill_3axis_300").unwrap();
    let machines = fx.data_dir.join("machines");
    std::fs::create_dir_all(&machines).unwrap();
    std::fs::write(machines.join("mill_3axis_300.toml"), template.machine_toml).unwrap();
    std::fs::write(machines.join("broken.toml"), "schema_version = 'x'").unwrap();
    let page: ListPage<MachineSummary> = get(&fx, "/api/v1/machines").await;
    assert_eq!(page.items.len(), 2);
    assert!(page.items[0].error.is_some(), "{:?}", page.items[0]);
    assert_eq!(page.items[1].kinematics, "cartesian");
    assert_eq!(page.items[1].board_ids, vec!["board0".to_owned()]);
    let response = call(&fx, Method::GET, "/api/v1/machines/mill_3axis_300", "", &[]).await;
    assert!(response.headers()[header::ETAG].to_str().unwrap().starts_with("\"rev-"));
    let def: MachineDefinition = json(response).await;
    assert_eq!(def, template.definition().unwrap());
    let response = call(&fx, Method::GET, "/api/v1/machines/missing", "", &[]).await;
    error(response, StatusCode::NOT_FOUND, "machine_not_found").await;
    let response = call(&fx, Method::GET, "/api/v1/machines/Bad-Id", "", &[]).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_id").await;
}

#[tokio::test]
async fn built_in_templates_are_listed() {
    let fx = fixture("templates", |_| {});
    let page: ListPage<TemplateSummary> = get(&fx, "/api/v1/machines/templates").await;
    let delta = page.items.iter().find(|t| t.template_id == "delta_spindle").expect("delta_spindle");
    assert_eq!((delta.kinematics.as_str(), delta.axes.len()), ("delta", 3));
    assert_eq!(delta.processes, ["milling"]);
    assert_eq!(page.items.len(), bench_config::MACHINE_TEMPLATES.len());
}

#[tokio::test]
async fn board_files_with_diagnostics() {
    let fx = fixture("boards", |_| {});
    let sd = fx.data_dir.join("fleet/board0/sd");
    std::fs::create_dir_all(&sd).unwrap();
    let text = machine_template("mill_3axis_300").unwrap().config_ini;
    std::fs::write(sd.join("config.ini"), text).unwrap();
    let view: BoardFileView = get(&fx, "/api/v1/boards/board0/config").await;
    assert_eq!(view.text, text);
    assert_eq!(view.size_bytes, text.len() as u64);
    assert!(view.etag.starts_with("sha256:") && view.modified_at.ends_with('Z'), "{view:?}");
    let response = call(&fx, Method::GET, "/api/v1/boards/board0/simulation_ini", "", &[]).await;
    error(response, StatusCode::CONFLICT, "config_missing").await;
    std::fs::write(sd.join("simulation.ini"), "[thermal]\nnot a line\n").unwrap();
    let view: BoardFileView = get(&fx, "/api/v1/boards/board0/simulation_ini").await;
    assert!(!view.diagnostics.is_empty(), "{view:?}");
    let response = call(&fx, Method::GET, "/api/v1/boards/board7/config", "", &[]).await;
    error(response, StatusCode::NOT_FOUND, "board_not_found").await;
    let response = call(&fx, Method::GET, "/api/v1/boards/board01/config", "", &[]).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_id").await;
}

#[tokio::test]
async fn framework_errors_use_the_error_body() {
    let fx = fixture("errors", |_| {});
    let response = call(&fx, Method::GET, "/api/v1/nothing", "", &[]).await;
    error(response, StatusCode::NOT_FOUND, "not_found").await;
    let response = call(&fx, Method::DELETE, "/api/v1/health", "", &[]).await;
    error(response, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed").await;
    let response = call(&fx, Method::GET, "/api/v1/ws", "", &[]).await;
    assert!(response.status().is_client_error());
    let body: ApiErrorBody = json(response).await;
    assert!(!body.code.is_empty());
}

#[tokio::test]
async fn cors_only_for_the_dev_origin() {
    let fx = fixture("cors", |c| c.dev_origin = Some("http://localhost:5173".into()));
    let dev = [("origin", "http://localhost:5173")];
    let response = call(&fx, Method::GET, "/api/v1/health", "", &dev).await;
    assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "http://localhost:5173");
    let response = call(&fx, Method::OPTIONS, "/api/v1/sessions/live_mill/playback", "", &dev).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(response.headers()[header::ACCESS_CONTROL_ALLOW_METHODS].to_str().unwrap().contains("POST"));
    let other = [("origin", "http://evil.example")];
    let response = call(&fx, Method::GET, "/api/v1/health", "", &other).await;
    assert!(response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    let response = call(&fx, Method::OPTIONS, "/api/v1/health", "", &other).await;
    assert_ne!(response.status(), StatusCode::NO_CONTENT);
}

/// Compare repeated in-process requests on the same router, excluding setup and the cold request.
#[tokio::test]
async fn repeated_static_documents_keep_the_same_bytes() {
    let fx = fixture("static_documents", |_| {});
    let app = router(Arc::clone(&fx.state));
    for path in ["/api/v1/openapi.json", "/api/v1/design/catalogue", "/api/v1/shop/catalogue"] {
        let request = || {
            Request::builder().uri(path).header(header::HOST, "127.0.0.1").body(Body::empty()).unwrap()
        };
        let first = app.clone().oneshot(request()).await.unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let expected = to_bytes(first.into_body(), 1 << 24).await.unwrap();
        let mut times = Vec::new();
        for _ in 0..31 {
            let start = std::time::Instant::now();
            let response = app.clone().oneshot(request()).await.unwrap();
            assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
            let body = to_bytes(response.into_body(), 1 << 24).await.unwrap();
            times.push(start.elapsed().as_nanos());
            assert_eq!(body, expected);
        }
        times.sort_unstable();
        println!(
            r#"{{"type":"result","path":"{path}","median_ns":{},"bytes":{}}}"#,
            times[15],
            expected.len()
        );
    }
}
