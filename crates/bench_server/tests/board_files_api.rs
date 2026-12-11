//! The board file and compatibility routes (spec 06 sections 6.6.5 and 6.6.6).
mod common;

use axum::http::{Method, StatusCode};
use common::api::{bytes, call, error};
use common::{fixture, Fixture};
use serde_json::{json, Value};

async fn ok(fx: &Fixture, method: Method, uri: &str, body: Option<Value>) -> Value {
    let response = call(fx, method, uri, body, None).await;
    let status = response.status();
    let body = bytes(response).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

/// A stored `mill_3axis_300` machine with `board0` and an empty SD folder.
async fn mill_board(name: &str) -> (Fixture, Value) {
    let fx = fixture(name, |_| {});
    let body =
        json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "Mill", "id": "mill" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let definition = serde_json::from_slice(&bytes(response).await).unwrap();
    let board = bench_server::live_board::board_definition("mill", 39000);
    let folder = fx.data_dir.join("fleet/board0");
    std::fs::create_dir_all(folder.join("sd")).unwrap();
    std::fs::write(folder.join("board.toml"), board.to_toml().unwrap()).unwrap();
    (fx, definition)
}

#[tokio::test]
async fn generate_write_check_backup_and_restore() {
    let (fx, definition) = mill_board("board_files").await;
    let preview = ok(&fx, Method::POST, "/boards/board0/config/generate", Some(json!({}))).await;
    assert!(preview["written"].is_null());
    assert!(preview["unified_diff_against_current"].as_str().unwrap().starts_with("--- config.ini"));
    let made = ok(&fx, Method::POST, "/boards/board0/config/generate?write=true", Some(json!({}))).await;
    let first = made["written"]["etag"].as_str().unwrap().to_owned();
    assert_eq!(made["written"]["compatibility"]["summary"]["errors"], 0, "{made}");
    let text = made["text"].as_str().unwrap();

    let put = |text: String, base: &str| json!({ "text": text, "base_etag": base });
    let response =
        call(&fx, Method::PUT, "/boards/board0/config", Some(put("x".into(), "sha256:00")), None).await;
    error(response, StatusCode::PRECONDITION_FAILED, "stale_config").await;
    let edited = format!("{text}# edited\n");
    let saved = ok(&fx, Method::PUT, "/boards/board0/config", Some(put(edited, &first))).await;
    let second = saved["etag"].as_str().unwrap().to_owned();
    assert_ne!(first, second);

    let backups = ok(&fx, Method::GET, "/boards/board0/config/backups", None).await;
    let name = backups["items"][0]["name"].as_str().unwrap().to_owned();
    let restore = json!({ "name": name, "base_etag": second });
    let restored = ok(&fx, Method::POST, "/boards/board0/config/restore", Some(restore)).await;
    assert_eq!(restored["etag"], first.as_str());
    let unknown = json!({ "name": "config.ini.bak-19990101-000000", "base_etag": first });
    let response = call(&fx, Method::POST, "/boards/board0/config/restore", Some(unknown), None).await;
    error(response, StatusCode::NOT_FOUND, "not_found").await;

    // Unsaved text and the validate route are checked without writing.
    let empty = json!({ "config_text": "" });
    let report = ok(&fx, Method::POST, "/boards/board0/compatibility/check", Some(empty)).await;
    assert!(report["summary"]["errors"].as_u64().unwrap() > 0, "{report}");
    let report = ok(&fx, Method::POST, "/machines/validate?board_id=board0", Some(definition)).await;
    assert_eq!(report["compatibility"]["summary"]["errors"], 0, "{report}");
    let sim = json!({ "text": "[network]\n", "base_etag": null });
    let response = call(&fx, Method::PUT, "/boards/board0/simulation_ini", Some(sim), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    let response = call(&fx, Method::GET, "/boards/board7/compatibility", None, None).await;
    error(response, StatusCode::NOT_FOUND, "board_not_found").await;
}

#[tokio::test]
async fn a_suggested_fix_is_previewed_and_applied() {
    let (fx, _) = mill_board("board_fix").await;
    // A card with files but no config.ini: the offered fix generates one.
    std::fs::write(fx.data_dir.join("fleet/board0/sd/note.txt"), "x").unwrap();
    let report = ok(&fx, Method::GET, "/boards/board0/compatibility", None).await;
    let findings = report["findings"].as_array().unwrap();
    let (finding, index) = findings
        .iter()
        .find_map(|f| {
            let suggestions = f["suggestions"].as_array()?;
            let index = suggestions.iter().position(|s| {
                ["edit_config", "generate_config"].contains(&s["type"].as_str().unwrap_or_default())
            })?;
            Some((f["finding_id"].clone(), index))
        })
        .unwrap_or_else(|| panic!("no config fix offered: {report}"));
    let request = json!({ "finding_id": finding, "suggestion_index": index });
    let preview =
        ok(&fx, Method::POST, "/boards/board0/compatibility/preview_fix", Some(request.clone())).await;
    let proposal = &preview["config_proposal"];
    assert!(!proposal["unified_diff"].as_str().unwrap().is_empty());
    let mut stale = request.clone();
    stale["base_config_etag"] = json!("sha256:00");
    let response = call(&fx, Method::POST, "/boards/board0/compatibility/apply_fix", Some(stale), None).await;
    error(response, StatusCode::PRECONDITION_FAILED, "stale_config").await;
    let mut apply = request;
    apply["base_config_etag"] = proposal["base_etag"].clone();
    let applied = ok(&fx, Method::POST, "/boards/board0/compatibility/apply_fix", Some(apply)).await;
    assert_eq!(applied["written"], json!(["config.ini"]));
    let text = std::fs::read_to_string(fx.data_dir.join("fleet/board0/sd/config.ini")).unwrap();
    assert_eq!(text, proposal["text"].as_str().unwrap());
}

#[tokio::test]
async fn warnings_are_acknowledged_until_their_values_change_and_the_diff_shows_the_fixes() {
    let (fx, _) = mill_board("board_ack").await;
    let made = ok(&fx, Method::POST, "/boards/board0/config/generate?write=true", Some(json!({}))).await;
    let text = made["text"].as_str().unwrap().to_owned();
    std::fs::remove_file(fx.data_dir.join("fleet/board0/sd/config.ini")).unwrap();
    let absent = ok(&fx, Method::POST, "/boards/board0/config/diff", Some(json!({}))).await;
    assert_eq!(absent["current_text"], "");
    assert_eq!(absent["required_text"], text.as_str(), "{absent}");
    // Turning the web server off is a warning with a fix.
    let off = text.replace("webserver_enable = true", "webserver_enable = false");
    assert_ne!(off, text, "{text}");
    std::fs::write(fx.data_dir.join("fleet/board0/sd/config.ini"), &off).unwrap();

    let diff = ok(&fx, Method::POST, "/boards/board0/config/diff", Some(json!({}))).await;
    assert_eq!(diff["current_text"], off.as_str());
    assert!(diff["required_text"].as_str().unwrap().contains("webserver_enable = true"), "{diff}");
    assert_eq!(diff["hunks"][0]["section"], "network", "{diff}");
    assert_eq!(diff["hunks"][0]["kind"], "change");

    let uri = "/boards/board0/compatibility/acknowledge";
    let session = "/sessions/live_mill/compatibility";
    let ack = format!("{session}/acknowledge");
    let before = ok(&fx, Method::GET, session, None).await;
    assert_eq!(before["items"][0]["board_id"], "board0");
    let acknowledged = |report: &Value| {
        let findings = report["findings"].as_array().unwrap();
        findings.iter().find(|f| f["code"] == "CFG_W015").unwrap()["acknowledged"].clone()
    };
    assert_eq!(acknowledged(&before["items"][0]["report"]), false);
    let mixed = json!({ "codes": ["CFG_W015", "CFG_I001"] });
    let refused = call(&fx, Method::POST, &ack, Some(mixed), None).await;
    error(refused, StatusCode::UNPROCESSABLE_ENTITY, "not_acknowledgeable").await;
    let unchanged = ok(&fx, Method::GET, session, None).await;
    assert_eq!(acknowledged(&unchanged["items"][0]["report"]), false);
    let codes = json!({ "codes": ["CFG_W015"] });
    let report = ok(&fx, Method::POST, &ack, Some(codes)).await;
    assert_eq!(acknowledged(&report["items"][0]["report"]), true);
    let again = ok(&fx, Method::GET, "/boards/board0/compatibility", None).await;
    assert_eq!(acknowledged(&again), true);
    let info = json!({ "codes": ["CFG_I001"] });
    let response = call(&fx, Method::POST, uri, Some(info), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "not_acknowledgeable").await;
}

/// Findings with `code` in the board's current report.
async fn count(fx: &Fixture, code: &str) -> usize {
    let report = ok(fx, Method::GET, "/boards/board0/compatibility", None).await;
    report["findings"].as_array().unwrap().iter().filter(|f| f["code"] == code).count()
}

#[tokio::test]
async fn outside_changes_and_imported_values_are_reported() {
    let (fx, mut definition) = mill_board("board_changes").await;
    let made = ok(&fx, Method::POST, "/boards/board0/config/generate?write=true", Some(json!({}))).await;
    assert_eq!(count(&fx, "CFG_I004").await, 0, "the first check has nothing to compare with");
    let path = fx.data_dir.join("fleet/board0/sd/config.ini");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}# by hand\n")).unwrap();
    assert_eq!(count(&fx, "CFG_I004").await, 1);
    assert_eq!(count(&fx, "CFG_I004").await, 0, "reported once");
    let etag = ok(&fx, Method::GET, "/boards/board0/config", None).await["etag"].clone();
    let put = json!({ "text": made["text"], "base_etag": etag });
    ok(&fx, Method::PUT, "/boards/board0/config", Some(put)).await;
    assert_eq!(count(&fx, "CFG_I004").await, 0, "the bench's own write is not an outside change");

    assert_eq!(count(&fx, "CFG_I003").await, 0);
    definition["field_notes"] = json!([{ "path": "/axes/0/max", "origin": "imported" }]);
    let response = call(&fx, Method::PUT, "/machines/mill", Some(definition), Some(1)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(count(&fx, "CFG_I003").await, 1);
}

#[tokio::test]
async fn a_machine_from_a_template_comes_with_a_checked_board() {
    let base = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let fx = fixture("template_board", |config| config.board_port_base = base.clamp(20_000, 60_000));
    let body = json!({ "template_id": "mill_3axis_300", "name": "Mill", "id": "mill" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let board = ok(&fx, Method::GET, "/boards/board0", None).await;
    assert_eq!(board["definition"]["machine_id"], "mill");
    let report = ok(&fx, Method::GET, "/boards/board0/compatibility", None).await;
    assert_eq!(report["summary"]["errors"], 0, "{report}");
    assert_eq!(report["summary"]["warnings"], 0, "{report}");
}

#[tokio::test]
async fn a_stopped_board_declares_nothing_and_an_unknown_one_is_not_found() {
    let (fx, _) = mill_board("Declares").await;
    let found = ok(&fx, Method::GET, "/boards/board0/declarations", None).await;
    assert_eq!(found, json!({ "actuators": [], "pins": [] }));
    let response = call(&fx, Method::GET, "/boards/board9/declarations", None, None).await;
    error(response, StatusCode::NOT_FOUND, "board_not_found").await;
}
