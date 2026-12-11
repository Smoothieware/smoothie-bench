//! Adaptive-resolution routes (plan 12 AR-18): statistics and policy, pins, level requests, view hints (stale
//! `seq` dropped, invalid hints refused), resample jobs, the flow commands and the `resolution` WebSocket topic.
mod common;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::{router, serve};
use bench_types::api::{ClientMessage, ListPage, ServerMessage, Topic};
use bench_types::resolution::{
    FlowCause, FlowState, FlowStateKind, FlowStatus, JobState, JobView, PinView, ResolutionCommand,
    ResolutionMode, ResolutionStats, ViewCamera, ViewHint, ViewportPx,
};
use bench_types::snapshot::{ControlCommand, Snapshot};
use common::{fixture, snapshot, Fixture};
use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;

const WP: &str = "/api/v1/sessions/live_mill/workpieces/stock";

async fn call(fx: &Fixture, method: Method, uri: &str, body: &str) -> Response {
    let mut request = Request::builder().method(method).uri(uri);
    if !body.is_empty() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap()
}

async fn json<T: DeserializeOwned>(response: Response) -> T {
    let body = to_bytes(response.into_body(), 1 << 24).await.unwrap();
    serde_json::from_slice(&body).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&body)))
}

fn stats(mode: ResolutionMode) -> ResolutionStats {
    let mut stats = ResolutionStats { workpiece_id: "stock".into(), ..ResolutionStats::default() };
    stats.policy.mode = mode;
    stats
}

fn held() -> FlowStatus {
    FlowStatus {
        flow: FlowState {
            state: FlowStateKind::Held,
            primary: Some(FlowCause::MemoryBudget),
            others: Vec::new(),
            window_us: 0,
        },
        suggestions: vec!["raise_memory_budget".into()],
        resume_automatically: true,
        first_grant_sent: true,
        ..FlowStatus::default()
    }
}

fn publish(fx: &Fixture, id: u64, mode: ResolutionMode, flow: FlowStatus) {
    let snap = Snapshot { resolution: Some(stats(mode)), flow, ..snapshot(id, 0, 0) };
    fx.snapshots.send_replace(Some(Arc::new(snap)));
}

/// Publishes snapshot `id` shortly after a command, as the simulator does.
fn publish_later(fx: &Fixture, id: u64, mode: ResolutionMode, flow: FlowStatus) {
    let sender = fx.snapshots.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let snap = Snapshot { resolution: Some(stats(mode)), flow, ..snapshot(id, 0, 0) };
        sender.send_replace(Some(Arc::new(snap)));
    });
}

fn resolution_commands(fx: &Fixture) -> Vec<ResolutionCommand> {
    fx.sink
        .commands
        .lock()
        .unwrap()
        .iter()
        .filter_map(|c| match c {
            ControlCommand::Resolution(json) => Some(serde_json::from_str(json).expect("command json")),
            _ => None,
        })
        .collect()
}

fn hint(client: &str, seq: u64, fov: f64) -> ViewHint {
    ViewHint {
        client_id: client.into(),
        camera: ViewCamera::Perspective {
            position: [0.0, -100.0, 100.0],
            target: [0.0; 3],
            up: [0.0, 0.0, 1.0],
            fov_y_deg: fov,
        },
        viewport_px: ViewportPx { width: 800, height: 600 },
        frame: "machine".into(),
        focus_point: None,
        seq,
    }
}

#[tokio::test]
async fn resolution_stats_and_policy_update() {
    let fx = fixture("res-policy", |_| {});
    assert_eq!(call(&fx, Method::GET, &format!("{WP}/resolution"), "").await.status(), StatusCode::NOT_FOUND);
    publish(&fx, 1, ResolutionMode::Optimized, FlowStatus::default());
    let got: ResolutionStats = json(call(&fx, Method::GET, &format!("{WP}/resolution"), "").await).await;
    assert_eq!(got.policy.mode, ResolutionMode::Optimized);
    publish_later(&fx, 2, ResolutionMode::Full, FlowStatus::default());
    let response = call(&fx, Method::PUT, &format!("{WP}/resolution"), r#"{"mode":"full"}"#).await;
    assert_eq!(response.status(), StatusCode::OK);
    let after: ResolutionStats = json(response).await;
    assert_eq!(after.policy.mode, ResolutionMode::Full);
    let sent = resolution_commands(&fx);
    assert!(
        matches!(&sent[0], ResolutionCommand::SetPolicy { patch } if patch.mode == Some(ResolutionMode::Full))
    );
    let bad = call(&fx, Method::PUT, &format!("{WP}/resolution"), r#"{"mode":"sideways"}"#).await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let other = call(&fx, Method::GET, "/api/v1/sessions/live_mill/workpieces/nope/resolution", "").await;
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn metrics_report_queued_and_running_refinement() {
    let fx = fixture("res-metrics", |_| {});
    let stats = ResolutionStats { refine_queue: 3, refine_running: 2, ..stats(ResolutionMode::Optimized) };
    fx.snapshots.send_replace(Some(Arc::new(Snapshot { resolution: Some(stats), ..snapshot(1, 0, 0) })));
    let metrics: serde_json::Value = json(call(&fx, Method::GET, "/api/v1/metrics", "").await).await;
    assert_eq!(metrics["bench_refine_jobs{session=\"live_mill\"}"], 5.0);
    assert!(metrics.as_object().unwrap().keys().all(|key| !key.starts_with("bench_tiles_by_level")));
}

#[tokio::test]
async fn pins_and_level_requests_forward_commands() {
    let fx = fixture("res-pins", |_| {});
    publish(&fx, 1, ResolutionMode::Optimized, FlowStatus::default());
    let response = call(
        &fx,
        Method::POST,
        &format!("{WP}/pins"),
        r#"{"pin_id":"keep","min":[0,0,0],"max":[5,5,5],"level":0}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let pin: PinView = json(response).await;
    assert_eq!(pin.pin_id, "keep");
    let generated: PinView =
        json(call(&fx, Method::POST, &format!("{WP}/pins"), r#"{"min":[0,0,0],"max":[1,1,1]}"#).await).await;
    assert!(generated.pin_id.starts_with("pin_"));
    assert_eq!(
        call(&fx, Method::DELETE, &format!("{WP}/pins/keep"), "").await.status(),
        StatusCode::NO_CONTENT
    );
    let request =
        call(&fx, Method::POST, &format!("{WP}/request_level"), r#"{"min":[0,0,0],"max":[1,1,1],"level":0}"#)
            .await;
    assert_eq!(request.status(), StatusCode::ACCEPTED);
    let sent = resolution_commands(&fx);
    assert!(matches!(&sent[0], ResolutionCommand::Pin { pin_id, .. } if pin_id == "keep"));
    assert!(matches!(&sent[2], ResolutionCommand::Unpin { pin_id } if pin_id == "keep"));
    assert!(matches!(&sent[3], ResolutionCommand::RequestLevel { ttl_ms: 2000, .. }));
}

#[tokio::test]
async fn view_hints_drop_stale_seq_and_refuse_invalid() {
    let fx = fixture("res-hints", |_| {});
    let uri = "/api/v1/sessions/live_mill/view_hint";
    let body = |h: &ViewHint| serde_json::to_string(h).unwrap();
    assert_eq!(
        call(&fx, Method::POST, uri, &body(&hint("ui", 5, 45.0))).await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(
        call(&fx, Method::POST, uri, &body(&hint("ui", 4, 45.0))).await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(
        call(&fx, Method::POST, uri, &body(&hint("ui", 5, 45.0))).await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(
        call(&fx, Method::POST, uri, &body(&hint("other", 1, 45.0))).await.status(),
        StatusCode::ACCEPTED
    );
    let invalid = call(&fx, Method::POST, uri, &body(&hint("ui", 9, 0.0))).await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let error: serde_json::Value = json(invalid).await;
    assert_eq!(error["code"], "invalid_view_hint");
    // Only seq 5 of "ui" and seq 1 of "other" reached the simulator.
    let sent = resolution_commands(&fx);
    assert_eq!(sent.len(), 2);
    // A flood of 1000 hints only forwards increasing sequence numbers and stays fast.
    let started = std::time::Instant::now();
    for seq in (100..1100).rev() {
        let _ = call(&fx, Method::POST, uri, &body(&hint("flood", seq, 45.0))).await;
    }
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(resolution_commands(&fx).len(), 3);
}

#[tokio::test]
async fn resample_creates_a_job() {
    let fx = fixture("res-jobs", |_| {});
    publish(&fx, 1, ResolutionMode::Optimized, FlowStatus::default());
    let response = call(&fx, Method::POST, &format!("{WP}/resample"), r#"{"pitch_mm":0.2}"#).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let job: JobView = json(response).await;
    assert_eq!(job.state, JobState::Done);
    let listed: ListPage<JobView> =
        json(call(&fx, Method::GET, "/api/v1/jobs?session_id=live_mill", "").await).await;
    assert_eq!(listed.items.len(), 1);
    let one: JobView = json(call(&fx, Method::GET, &format!("/api/v1/jobs/{}", job.job_id), "").await).await;
    assert_eq!(one.job_id, job.job_id);
    assert_eq!(
        call(&fx, Method::DELETE, &format!("/api/v1/jobs/{}", job.job_id), "").await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(call(&fx, Method::GET, "/api/v1/jobs/none", "").await.status(), StatusCode::NOT_FOUND);
    let bad = call(&fx, Method::POST, &format!("{WP}/resample"), r#"{"pitch_mm":0}"#).await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        matches!(&resolution_commands(&fx)[0], ResolutionCommand::Resample { pitch_mm, .. } if (*pitch_mm - 0.2).abs() < 1e-12)
    );
}

#[tokio::test]
async fn flow_read_and_commands() {
    let fx = fixture("res-flow", |_| {});
    publish(&fx, 1, ResolutionMode::Optimized, held());
    let flow: FlowStatus = json(call(&fx, Method::GET, "/api/v1/sessions/live_mill/flow", "").await).await;
    assert_eq!(flow.flow.state, FlowStateKind::Held);
    publish_later(&fx, 2, ResolutionMode::Optimized, FlowStatus::default());
    let after: FlowStatus =
        json(call(&fx, Method::POST, "/api/v1/sessions/live_mill/flow", r#"{"action":"resume_now"}"#).await)
            .await;
    assert_eq!(after.flow.state, FlowStateKind::Running);
    publish_later(&fx, 3, ResolutionMode::Optimized, FlowStatus::default());
    let toggled = call(
        &fx,
        Method::POST,
        "/api/v1/sessions/live_mill/flow",
        r#"{"action":"set_resume_automatically","on":false}"#,
    )
    .await;
    assert_eq!(toggled.status(), StatusCode::OK);
    let bad = call(&fx, Method::POST, "/api/v1/sessions/live_mill/flow", r#"{"action":"explode"}"#).await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let sent = resolution_commands(&fx);
    assert_eq!(sent[0], ResolutionCommand::ResumeNow);
    assert_eq!(sent[1], ResolutionCommand::SetResumeAutomatically { on: false });
}

#[tokio::test]
async fn pace_uses_snapshot_numbers_and_forwards_an_override() {
    let fx = fixture("pace", |_| {});
    let flow = FlowStatus {
        records_in_per_s: 100.0,
        processed_per_s: 50.0,
        queue_fill: 0.75,
        backlog_ms: 60.0,
        ..held()
    };
    publish(&fx, 1, ResolutionMode::Optimized, flow);
    let status: serde_json::Value =
        json(call(&fx, Method::GET, "/api/v1/sessions/live_mill/pace", "").await).await;
    assert_eq!(status["state"], "held");
    assert_eq!(status["primary_cause"], "memory_budget");
    assert_eq!(status["numbers"]["records_in_per_s"], 100.0);
    assert_eq!(status["numbers"]["events_processed_per_s"], 50.0);
    assert_eq!(status["numbers"]["queue_fill"], 0.75);
    assert_eq!(status["numbers"]["backlog_us"], 60_000);
    assert_eq!(
        call(&fx, Method::POST, "/api/v1/sessions/live_mill/pace/resume_now", "").await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(resolution_commands(&fx), vec![ResolutionCommand::ResumeNow]);
}

#[tokio::test]
async fn websocket_resolution_topic_and_view_hint() {
    let fx = fixture("res-ws", |_| {});
    publish(&fx, 1, ResolutionMode::Optimized, FlowStatus::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let state = Arc::clone(&fx.state);
    tokio::spawn(async move {
        let _ = serve(listener, state, std::future::pending()).await;
    });
    let (mut socket, _) =
        tokio_tungstenite::connect_async(format!("ws://{address}/api/v1/ws")).await.unwrap();
    let send = |m: &ClientMessage| Message::Text(serde_json::to_string(m).unwrap());
    socket.send(send(&ClientMessage::Hello { client: "test".into(), api_version: 1 })).await.unwrap();
    socket
        .send(send(&ClientMessage::Subscribe {
            id: "r".into(),
            topics: vec![Topic::Resolution { session_id: "live_mill".into() }],
        }))
        .await
        .unwrap();
    socket
        .send(send(&ClientMessage::ViewHint { session_id: "live_mill".into(), hint: hint("ws", 1, 45.0) }))
        .await
        .unwrap();
    let mut saw_resolution = false;
    let mut saw_held = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(saw_resolution && saw_held) && tokio::time::Instant::now() < deadline {
        let Ok(Some(Ok(Message::Text(text)))) =
            tokio::time::timeout(Duration::from_secs(2), socket.next()).await
        else {
            break;
        };
        if let Ok(ServerMessage::Resolution { flow, stats, .. }) =
            serde_json::from_str::<ServerMessage>(&text)
        {
            assert_eq!(stats.map(|s| s.workpiece_id), Some("stock".to_owned()));
            if saw_resolution && flow.flow.state == FlowStateKind::Held {
                saw_held = true;
            }
            if !saw_resolution {
                saw_resolution = true;
                publish(&fx, 2, ResolutionMode::Optimized, held());
            }
        }
    }
    assert!(saw_resolution && saw_held, "resolution messages: first {saw_resolution}, held {saw_held}");
    assert!(resolution_commands(&fx)
        .iter()
        .any(|c| matches!(c, ResolutionCommand::ViewHint { hint } if hint.client_id == "ws")));
}

#[tokio::test]
async fn full_mode_that_does_not_fit_is_refused_at_creation() {
    let fx = fixture("res-full-gate", |_| {});
    let base = "/api/v1/sessions/live_mill/workpieces";
    // 10 x 10 x 5 m at 0.02 mm: 5e11 rays, about 8 TB at full resolution (more than any test host has; a
    // 1 m stock needs 80 GB, which fits on a large build host).
    let big = |mode: &str| {
        format!(
            r#"{{"id":"big","shape":{{"kind":"box","size_mm":[10000,10000,5000]}},"pitch_mm":0.02,"resolution_mode":"{mode}"}}"#
        )
    };
    let refused = call(&fx, Method::POST, base, &big("full")).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: serde_json::Value = json(refused).await;
    assert_eq!(error["code"], "validation_failed");
    assert_eq!(error["details"]["violations"][0]["code"], "RES_FULL_TOO_BIG");
    assert!(error["details"]["suggested_pitch_mm"].as_f64().unwrap() > 0.02);
    assert!(fx.sink.commands.lock().unwrap().is_empty(), "nothing reaches the simulator");
    // `inherit` follows the session policy: Full in the latest snapshot refuses too.
    publish(&fx, 1, ResolutionMode::Full, FlowStatus::default());
    let inherited = call(&fx, Method::POST, base, &big("inherit")).await;
    assert_eq!(inherited.status(), StatusCode::UNPROCESSABLE_ENTITY);
    // The estimate says why: Full does not fit, Optimized is far smaller.
    let estimate: serde_json::Value = json(
        call(
            &fx,
            Method::POST,
            "/api/v1/workpieces/estimate",
            r#"{"shape":{"kind":"box","size_mm":[10000,10000,5000]},"pitch_mm":0.02}"#,
        )
        .await,
    )
    .await;
    assert_eq!(estimate["fits_budget_full"], false);
    assert!(
        estimate["optimized_estimate_bytes"].as_u64().unwrap() * 10
            < estimate["full_resolution_bytes"].as_u64().unwrap()
    );
    assert!(estimate["warnings"].as_array().unwrap().iter().any(|w| w == "RES_FULL_TOO_BIG"));
}
