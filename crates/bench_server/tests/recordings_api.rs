//! The recordings library and session recording routes (spec 06 section 6.17).
mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use bench_server::http::router;
use bench_types::snapshot::ControlCommand;
use bench_wire::sbrec::{entry, Meta, Writer};
use bench_wire::{put_record, record_kind};
use common::api::{bytes, call, error};
use common::{fixture, Fixture};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

async fn body(response: axum::response::Response) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}

fn recording() -> Vec<u8> {
    let meta = Meta {
        created: "2026-11-28 10:00:00".into(),
        bench_version: "t".into(),
        machine_id: "mill".into(),
        board_ids: vec!["board0".into()],
        ..Meta::default()
    };
    let mut writer = Writer::new(Vec::new(), &meta).unwrap();
    writer.append(entry::GENERATION_START, 0, 1, 0, None, br#"{"board_id":"board0"}"#).unwrap();
    writer.append(entry::MARKER, 0, 1, 5, None, br#"{"label":"first cut"}"#).unwrap();
    let mut packet = Vec::new();
    put_record(&mut packet, record_kind::DECLARE, 0, 1, 0, b"R\nA x alpha PA0 PA1 0 80\n");
    put_record(&mut packet, record_kind::STEP, 0, 1, 1_000, &[1]);
    put_record(&mut packet, record_kind::STEP, 0, 1, 3_000, &[1]);
    writer.append(entry::FROM_FIRMWARE, 0, 1, 9, Some(0), &packet).unwrap();
    writer.finish().unwrap()
}

async fn upload(fx: &Fixture, name: &str, data: Vec<u8>) -> axum::response::Response {
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/recordings?name={name}"))
        .body(Body::from(data))
        .unwrap();
    router(Arc::clone(&fx.state)).oneshot(request).await.unwrap()
}

#[tokio::test]
async fn recordings_are_uploaded_listed_read_renamed_and_deleted() {
    let fx = fixture("recordings", |_| {});
    let response = upload(&fx, "first", recording()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    error(upload(&fx, "first", recording()).await, StatusCode::CONFLICT, "recording_exists").await;
    error(
        upload(&fx, "junk", b"not a recording".to_vec()).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(upload(&fx, "..%2Fescape", recording()).await.status(), StatusCode::BAD_REQUEST);

    let list = body(call(&fx, Method::GET, "/recordings", None, None).await).await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "a refused upload leaves nothing: {list}");
    assert_eq!((&items[0]["records"], &items[0]["duration_us"]), (&json!(3), &json!(0)), "{list}");
    assert_eq!(std::fs::read_dir(fx.data_dir.join("recordings")).unwrap().count(), 1);

    let details = body(call(&fx, Method::GET, "/recordings/first", None, None).await).await;
    assert_eq!(details["markers"][0]["label"], "first cut");
    assert_eq!(details["generations"][0]["board_id"], "board0");

    let events = call(&fx, Method::GET, "/recordings/first/events.jsonl", None, None).await;
    let text = String::from_utf8(bytes(events).await).unwrap();
    assert!(text.lines().count() >= 2, "{text}");
    assert!(text.lines().all(|l| serde_json::from_str::<Value>(l).is_ok()), "{text}");
    let download = call(&fx, Method::GET, "/recordings/first/download", None, None).await;
    assert_eq!(bytes(download).await, recording());

    let rename = json!({ "name": "second" });
    let response = call(&fx, Method::PATCH, "/recordings/first", Some(rename), None).await;
    assert_eq!(body(response).await["id"], "second");
    let response = call(&fx, Method::GET, "/recordings/first", None, None).await;
    error(response, StatusCode::NOT_FOUND, "recording_not_found").await;
    let response = call(&fx, Method::DELETE, "/recordings/second", None, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_session_recording_sends_the_file_and_the_context_to_the_simulator() {
    let fx = fixture("session-recording", |_| {});
    let status = body(call(&fx, Method::GET, "/sessions/live_mill/recording", None, None).await).await;
    assert_eq!(status["is_active"], false);
    let start = json!({ "action": "start", "name": "mill_test_1" });
    let response = call(&fx, Method::POST, "/sessions/live_mill/recording", Some(start), None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let stop = json!({ "action": "stop" });
    call(&fx, Method::POST, "/sessions/live_mill/recording", Some(stop), None).await;
    let commands = fx.sink.commands.lock().unwrap().clone();
    let ControlCommand::StartRecording { path, meta, boards } = &commands[0] else { panic!("{commands:?}") };
    assert!(path.ends_with("/recordings/mill_test_1.sbrec"), "{path}");
    let meta: Meta = serde_json::from_str(meta).unwrap();
    assert_eq!((meta.machine_id.as_str(), meta.board_ids.len()), ("mill", 1));
    assert!(boards.contains("board0"), "{boards}");
    assert_eq!(commands[1], ControlCommand::StopRecording);
}
