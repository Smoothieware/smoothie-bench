//! Server settings (spec 06 section 6.19) and `recorder.auto_start` (spec 01 section 1.16).
mod common;
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::router;
use bench_server::settings::Settings;
use bench_types::snapshot::ControlCommand;
use common::{fixture, Fixture};
use serde_json::{json as j, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

async fn call(fx: &Fixture, method: Method, uri: &str, body: &str) -> Response {
    let request = Request::builder().method(method).uri(uri).header(header::CONTENT_TYPE, "application/json");
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap()
}

async fn json(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap()
}

fn file(name: &str, text: Option<&str>) -> PathBuf {
    let path = std::env::temp_dir().join(format!("bench-settings-{name}-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    if let Some(text) = text {
        std::fs::write(&path, text).unwrap();
    }
    path
}

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn defaults_then_file_then_environment() {
    let path = file("layers", None);
    let s = Settings::load(&path, &[]).unwrap();
    assert!(!s.recorder_auto_start());
    assert_eq!(s.view().sources["recorder.auto_start"], "default");
    assert!(!s.allows_shutdown_endpoint());
    assert_eq!(s.shutdown_deadlines().board_ms, 3000);
    assert_eq!(s.shutdown_deadlines().simulator_ms, 5000);
    std::fs::write(&path, "[recorder]\nauto_start = true\n").unwrap();
    let s = Settings::load(&path, &[]).unwrap();
    assert!(s.recorder_auto_start());
    assert_eq!(s.view().sources["recorder.auto_start"], "file");
    let s = Settings::load(&path, &env(&[("SMOOTHIE_BENCH__RECORDER__AUTO_START", "false")])).unwrap();
    assert!(!s.recorder_auto_start());
    assert_eq!(s.view().sources["recorder.auto_start"], "env");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn shutdown_deadlines_must_fit_the_supervisor_wait() {
    let path = file(
        "shutdown",
        Some("[api]\nallow_shutdown_endpoint = true\n[shutdown]\nboard_ms = 25\nsimulator_ms = 100\n"),
    );
    let board_key = "SMOOTHIE_BENCH__SHUTDOWN__BOARD_MS";
    let s = Settings::load(&path, &env(&[(board_key, "50")])).unwrap();
    assert!(s.allows_shutdown_endpoint());
    assert_eq!(s.shutdown_deadlines().board_ms, 50);
    assert_eq!(s.view().sources["shutdown.board_ms"], "env");
    for invalid in ["0", "-1", "12.5", "2147483648"] {
        assert!(Settings::load(&path, &env(&[(board_key, invalid)]))
            .unwrap_err()
            .contains("shutdown.board_ms"));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn unknown_keys_and_wrong_types_are_refused_by_name() {
    let path = file("bad", Some("[recorder]\nauto_strat = true\n"));
    let error = Settings::load(&path, &[]).unwrap_err();
    assert!(error.contains("recorder.auto_strat") && error.contains("recorder.auto_start"), "{error}");
    std::fs::write(&path, "[recorder]\nauto_start = 3\n").unwrap();
    assert!(Settings::load(&path, &[]).unwrap_err().contains("recorder.auto_start"));
    assert!(Settings::load(&path, &env(&[("SMOOTHIE_BENCH__RECORDER__NOPE", "1")])).is_err());
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn patch_writes_the_file_and_refuses_what_it_may_not_change() {
    let path = file("patch", None);
    let settings = Settings::load(&path, &[]).unwrap();
    let fx = fixture("settings-patch", |c| c.settings = Arc::new(settings));
    let got = json(call(&fx, Method::GET, "/api/v1/settings", "").await).await;
    assert_eq!(got["recorder"]["auto_start"], false);
    let r = call(&fx, Method::PATCH, "/api/v1/settings", r#"{"recorder":{"auto_start":true}}"#).await;
    assert_eq!(r.status(), StatusCode::OK);
    let got = json(r).await;
    assert_eq!(
        (&got["recorder"]["auto_start"], &got["sources"]["recorder.auto_start"]),
        (&j!(true), &j!("file"))
    );
    assert!(Settings::load(&path, &[]).unwrap().recorder_auto_start(), "the change is on disk");
    for (body, code) in [
        (r#"{"api":{"port":1}}"#, "setting_not_runtime"),
        (r#"{"api":{"allow_shutdown_endpoint":true}}"#, "setting_not_runtime"),
        (r#"{"shutdown":{"board_ms":25}}"#, "setting_not_runtime"),
        (r#"{"recorder":{"auto_start":"yes"}}"#, "invalid_type"),
    ] {
        let r = call(&fx, Method::PATCH, "/api/v1/settings", body).await;
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let got = json(r).await;
        assert_eq!(got["details"]["violations"][0]["code"], code, "{got}");
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_key_set_by_the_environment_is_not_patched() {
    let path = file("env", None);
    let settings = Settings::load(&path, &env(&[("SMOOTHIE_BENCH__RECORDER__AUTO_START", "true")])).unwrap();
    let fx = fixture("settings-env", |c| c.settings = Arc::new(settings));
    let r = call(&fx, Method::PATCH, "/api/v1/settings", r#"{"recorder":{"auto_start":false}}"#).await;
    let got = json(r).await;
    assert_eq!(got["details"]["violations"][0]["code"], "setting_overridden", "{got}");
    assert!(!path.exists());
}

#[tokio::test]
async fn auto_start_records_a_new_session_only_when_set() {
    for on in [false, true] {
        let path = file(if on { "on" } else { "off" }, on.then_some("[recorder]\nauto_start = true\n"));
        let settings = Settings::load(&path, &[]).unwrap();
        let name = if on { "auto-on" } else { "auto-off" };
        let fx = fixture(name, |c| c.settings = Arc::new(settings));
        bench_server::http::recordings::auto_start(&fx.state, "mill").await;
        let started = fx
            .sink
            .commands
            .lock()
            .unwrap()
            .iter()
            .filter(|c| matches!(c, ControlCommand::StartRecording { .. }))
            .count();
        assert_eq!(started, usize::from(on));
        let _ = std::fs::remove_file(path);
    }
}

#[tokio::test]
async fn resolution_and_workpiece_keys_are_validated_saved_and_read_back() {
    let path = file("resolution", None);
    let settings = Settings::load(&path, &[]).unwrap();
    let fx = fixture("settings-resolution", |c| c.settings = Arc::new(settings));
    let r = call(
        &fx,
        Method::PATCH,
        "/api/v1/settings",
        r#"{"resolution":{"default_mode":"full","target_pixels_per_cell":2.0,"memory_budget_mb":0,"probe_pitch_mm":0.01},"workpiece":{"default_pitch_mm":0.2}}"#,
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let got = json(r).await;
    assert_eq!(got["resolution"]["default_mode"], "full");
    assert_eq!(got["resolution"]["memory_budget_mb"], 0);
    assert_eq!(got["workpiece"]["default_pitch_mm"], 0.2);
    let command = Settings::load(&path, &[]).unwrap().resolution_command();
    assert!(command.contains("SetPolicy") || command.contains("set_policy"), "{command}");
    assert!(command.contains("full"), "{command}");
    for body in [
        r#"{"resolution":{"default_mode":"huge"}}"#,
        r#"{"resolution":{"target_pixels_per_cell":100.0}}"#,
        r#"{"resolution":{"memory_budget_mb":10}}"#,
        r#"{"resolution":{"probe_pitch_mm":0.0}}"#,
        r#"{"workpiece":{"default_pitch_mm":5.0}}"#,
    ] {
        let r = call(&fx, Method::PATCH, "/api/v1/settings", body).await;
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(json(r).await["details"]["violations"][0]["code"], "out_of_range", "{body}");
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn pace_keys_are_checked_together_and_become_a_flow_command() {
    let path = file("pace", None);
    let settings = Settings::load(&path, &[]).unwrap();
    let fx = fixture("settings-pace", |c| c.settings = Arc::new(settings));
    let r = call(
        &fx,
        Method::PATCH,
        "/api/v1/settings",
        r#"{"pace":{"window_us":50000,"probe_window_us":100,"is_auto_resume":false,"lag_engage_us":300000,"lag_release_us":120000}}"#,
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let got = json(r).await;
    assert_eq!(got["pace"]["window_us"], 50000);
    assert_eq!(got["pace"]["is_auto_resume"], false);
    let command = Settings::load(&path, &[]).unwrap().flow_command();
    assert!(command.contains("50000") && command.contains("300000"), "{command}");
    for body in [
        r#"{"pace":{"window_us":10}}"#,
        r#"{"pace":{"probe_window_us":60000}}"#,
        r#"{"pace":{"lag_release_us":400000}}"#,
        r#"{"pace":{"lag_engage_us":600000}}"#,
    ] {
        let r = call(&fx, Method::PATCH, "/api/v1/settings", body).await;
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(json(r).await["details"]["violations"][0]["code"], "out_of_range", "{body}");
    }
    std::fs::remove_file(path).unwrap();
}
