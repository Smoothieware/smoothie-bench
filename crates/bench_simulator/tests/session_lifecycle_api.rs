//! Live session lifecycle through HTTP with the real simulator and no attached firmware.
#![allow(clippy::float_cmp)] // tests assert exact values of a deterministic computation
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use bench_server::http::{router, serve, ApiConfig, AppState, Shared};
use bench_server::runtime::RuntimeOptions;
use bench_simulator::session_journal::{journal_path, read_items};
use bench_types::NullLogger;
use bench_workpiece::shm::record::{decode_record, FLAG_UNIFORM};
use bench_workpiece::tile::TileView;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const MACHINE: &str = "mill_3axis_300";

struct Data(PathBuf);

impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn call(state: &Shared, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(format!("/api/v1{path}"));
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    let response = router(Arc::clone(state)).oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap() })
}

#[tokio::test]
async fn live_simulator_serves_an_empty_lattice_tile_over_http() {
    let (_data, state) = test_session("adaptive-empty");
    let (status, created) =
        call(&state, Method::POST, "/sessions", Some(json!({"kind": "live", "machine_id": MACHINE}))).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let session = format!("/sessions/{}", created["id"].as_str().unwrap());
    let stock = format!("{session}/workpieces");
    let (status, summary) = call(
        &state,
        Method::POST,
        &stock,
        Some(json!({
            "id": "bed", "shape": {"kind": "empty", "size_mm": [20.0, 20.0, 10.0]},
            "pitch_mm": 0.25, "resolution_mode": "optimized",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{summary}");
    assert_eq!(summary["tile_count_allocated"], 0);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::clone(&state), async move {
        let _ = stopped.await;
    }));
    let route = format!("/api/v1{stock}/bed/tiles/z/4/0/0/0");
    let response = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
            let request = format!("GET {route} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut response = Vec::new();
            socket.read_to_end(&mut response).await.unwrap();
            if !response.starts_with(b"HTTP/1.1 503 ") {
                break response;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let split = response.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap();
    let headers = std::str::from_utf8(&response[..split]).unwrap();
    assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
    assert!(headers.contains("content-type: application/vnd.smoothie-bench.tile"), "{headers}");
    let tile = decode_record(&response[split + 4..]).unwrap();
    assert_eq!(tile.header.id.level, 4);
    assert_eq!(tile.header.epoch, summary["epoch"].as_u64().unwrap() as u32);
    assert_eq!(tile.header.version, summary["version"].as_u64().unwrap());
    assert_ne!(tile.header.flags & FLAG_UNIFORM, 0);
    assert_eq!(tile.ray(0), Some([].as_slice()));
    assert_eq!(tile.ray(255), None);

    let (status, error) = call(&state, Method::GET, &format!("{stock}/bed/tiles/z/0/0/0/0"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["details"]["cell_level"], 4);
    let (status, error) = call(&state, Method::GET, &format!("{stock}/bed/tiles/z/-4/0/0/0"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["details"]["cell_level"], 4);
    assert_eq!(call(&state, Method::DELETE, &session, None).await.0, StatusCode::NO_CONTENT);
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}

fn test_session(label: &str) -> (Data, Shared) {
    let data = Data(std::env::temp_dir().join(format!("sb-session-api-{label}-{}", std::process::id())));
    std::fs::create_dir(&data.0).unwrap();
    std::fs::create_dir(data.0.join("machines")).unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bench_config/templates/mill_3axis_300/machine.toml");
    std::fs::copy(source, data.0.join("machines").join(format!("{MACHINE}.toml"))).unwrap();
    let state =
        AppState::new(ApiConfig { data_dir: data.0.clone(), ..ApiConfig::default() }, Arc::new(NullLogger));
    state.runtime.configure(RuntimeOptions {
        firmware: data.0.join("no-firmware"),
        simulator: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim")),
        // Exact boards only here; the fast board would sit next to the simulator.
        fastboard: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim"))
            .with_file_name("smoothie-bench-fastboard"),
        simulator_args: Vec::new(),
        is_unpinned_allowed: false,
    });
    (data, state)
}

#[tokio::test]
async fn live_session_creates_idempotently_then_stops_and_discards_only_on_request() {
    let (data, state) = test_session("lifecycle");
    let request = json!({"kind": "live", "machine_id": MACHINE});
    let (status, created) = call(&state, Method::POST, "/sessions", Some(request.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap();
    let path = format!("/sessions/{id}");
    let handle = state.sessions.get(id).unwrap();
    assert!(handle.board_ids.is_empty());
    let (status, refused) =
        call(&state, Method::POST, &format!("{path}/playback"), Some(json!({"seek_sim_time_us": 0}))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "not_replay");

    let (status, already) = call(&state, Method::POST, "/sessions", Some(request.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(already["id"], id);
    assert!(Arc::ptr_eq(&handle.process, &state.sessions.get(id).unwrap().process));

    let replay_path = state.recordings.path("square").unwrap();
    state.recordings.folder().unwrap();
    let raw = include_bytes!("../../../fixtures/streams/fw_square_full.rawrec.fixture");
    let definition = state.library.read(MACHINE).unwrap().definition;
    let expected_tree = definition.tree.clone();
    let meta = bench_ingest::sbrec::Meta {
        machine_id: MACHINE.to_owned(),
        definition: Some(serde_json::to_value(definition).unwrap()),
        ..Default::default()
    };
    let recording = bench_ingest::rawrec::convert(raw, Vec::new(), &meta).unwrap();
    std::fs::write(replay_path, recording).unwrap();

    let (status, replay) = call(
        &state,
        Method::POST,
        "/sessions",
        Some(json!({"kind": "replay", "recording_id": "square", "speed": 0.1})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{replay}");
    let replay_id = replay["id"].as_str().unwrap();
    assert!(replay_id.starts_with("replay_"));
    assert_eq!(replay["machine_id"], MACHINE);
    assert_ne!(replay["simulator"]["process_id"], created["simulator"]["process_id"]);
    let replay_reload = format!("/sessions/{replay_id}/reload_definition");
    assert_eq!(call(&state, Method::POST, &replay_reload, None).await.0, StatusCode::CONFLICT);
    let replay_handle = state.sessions.get(replay_id).unwrap();
    assert!(replay_handle.is_replay);
    let playback = format!("/sessions/{replay_id}/playback");
    let (status, paused) = call(&state, Method::POST, &playback, Some(json!({"is_paused": true}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(paused["is_paused"], true);
    let mut pause_snapshots = replay_handle.snapshots.clone();
    let stopped_time = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(snapshot) = pause_snapshots.borrow_and_update().as_ref() {
                if snapshot.session.is_paused {
                    break snapshot.sim_time_us;
                }
            }
            pause_snapshots.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let (status, ready) = call(&state, Method::GET, &playback, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ready["can_step"], true);
    assert_eq!(ready["can_seek"], true);
    assert!(ready["wall_to_sim_ratio"].as_f64().unwrap() >= 0.0);
    assert!(ready["max_sim_time_us"].as_u64().unwrap() > stopped_time);
    let density_path = format!("{playback}/density?bins=128");
    let (status, density) = call(&state, Method::GET, &density_path, None).await;
    assert_eq!(status, StatusCode::OK, "{density}");
    let bins = density["bins"].as_array().unwrap();
    assert_eq!(bins.len(), 128);
    assert_eq!(bins.iter().map(|bin| bin["steps"].as_u64().unwrap()).sum::<u64>(), 6400);
    assert_eq!(bins.iter().map(|bin| bin["records"].as_u64().unwrap()).sum::<u64>(), 6553);
    assert_eq!(density["to_us"], ready["max_sim_time_us"]);
    let invalid_bins = format!("{playback}/density?bins=2001");
    assert_eq!(call(&state, Method::GET, &invalid_bins, None).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(replay_handle.latest().unwrap().sim_time_us, stopped_time);
    let entry_records = replay_handle.latest().unwrap().session.boards[0].records;
    let event_step = Some(json!({ "step": { "events": 500 } }));
    assert_eq!(call(&state, Method::POST, &playback, event_step).await.0, StatusCode::OK);
    let stepped_time = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(snapshot) = pause_snapshots.borrow_and_update().as_ref() {
                if snapshot.session.boards[0].records >= entry_records + 500 {
                    assert_eq!(snapshot.session.boards[0].records, entry_records + 500);
                    assert!(snapshot.session.is_paused);
                    break snapshot.sim_time_us;
                }
            }
            pause_snapshots.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(replay_handle.latest().unwrap().sim_time_us, stepped_time);
    let time_step = Some(json!({ "step": { "sim_time_us": 500_000 } }));
    assert_eq!(call(&state, Method::POST, &playback, time_step).await.0, StatusCode::OK);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(snapshot) = pause_snapshots.borrow_and_update().as_ref() {
                if snapshot.sim_time_us > stepped_time {
                    assert!(snapshot.sim_time_us <= stepped_time + 500_000);
                    assert!(snapshot.session.is_paused);
                    break;
                }
            }
            pause_snapshots.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    let (status, resumed) = call(
        &state,
        Method::POST,
        &playback,
        Some(json!({
            "is_paused": false, "speed": 100.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resumed["speed"], 100.0);
    assert_eq!(resumed["speed_capped"], false);
    let mut replay_snapshots = replay_handle.snapshots.clone();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if replay_snapshots.borrow_and_update().as_ref().is_some_and(|snapshot| {
                snapshot.sim_time_us > stopped_time && snapshot.session.playback_speed == 100.0
            }) {
                break;
            }
            replay_snapshots.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let tree_route = format!("/sessions/{replay_id}/kinematic_tree");
    let (status, tree) = call(&state, Method::GET, &tree_route, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_value::<bench_config::KinematicTreeDefinition>(tree).unwrap(), expected_tree);
    let projected_route = format!("/sessions/{replay_id}/state?fields=axes,tool_pose");
    let (status, projected) = call(&state, Method::GET, &projected_route, None).await;
    assert_eq!(status, StatusCode::OK);
    let machine = projected["machine"].as_object().unwrap();
    assert_eq!(machine.len(), 2);
    assert!(machine["axes"].is_array());
    assert!(machine["tool_pose"]["position_mm"].is_array());

    let history_route = format!("/sessions/{replay_id}/state/history?fields=axes&every_us=100000");
    let (status, history) = call(&state, Method::GET, &history_route, None).await;
    assert_eq!(status, StatusCode::OK);
    let samples = history["items"].as_array().unwrap();
    assert!(!samples.is_empty());
    assert!(samples.iter().all(|item| item["machine"].as_object().unwrap().len() == 1));
    assert!(samples
        .windows(2)
        .all(|pair| pair[1]["sim_time_us"].as_u64().unwrap() - pair[0]["sim_time_us"].as_u64().unwrap()
            >= 100_000));
    let future = format!("{history_route}&from_us={}", u64::MAX);
    let (status, error) = call(&state, Method::GET, &future, None).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(error["code"], "range_not_available");
    assert!(error["details"]["available_to_us"].is_number());
    let path_route = format!("/sessions/{replay_id}/state/path");
    let trace = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let (status, path) = call(&state, Method::GET, &path_route, None).await;
            assert_eq!(status, StatusCode::OK);
            if path["points"].as_array().unwrap().len() > 2 {
                break path;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let points = trace["points"].as_array().unwrap();
    assert!(points.iter().all(|point| point["position_mm"].as_array().unwrap().len() == 3));
    let first = points[0]["sim_time_us"].as_u64().unwrap();
    let last = points.last().unwrap()["sim_time_us"].as_u64().unwrap();
    assert!(last > first);
    let sampled = format!("{path_route}?from_us={first}&to_us={last}&max_points=2");
    let (status, sampled) = call(&state, Method::GET, &sampled, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sampled["points"][0]["sim_time_us"], first);
    assert_eq!(sampled["points"][1]["sim_time_us"], last);
    let invalid = format!("{path_route}?max_points=0");
    assert!(call(&state, Method::GET, &invalid, None).await.0.is_client_error());
    let stream_route = format!("/sessions/{replay_id}/stream");
    let stream = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (status, stats) = call(&state, Method::GET, &stream_route, None).await;
            assert_eq!(status, StatusCode::OK);
            if stats["items"][0]["board_id"].is_string() {
                break stats;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(stream["items"][0]["board_id"], "board0");
    // A rate needs two progress reports: null before the second one, a number after it. Which of the two
    // this request sees depends on the host load; the first-sample null is unit-tested in `stream.rs`.
    let rate = &stream["items"][0]["records_per_s"];
    assert!(rate.is_null() || rate.as_f64().is_some_and(|per_second| per_second >= 0.0), "{rate}");
    let replay_journal = journal_path(&data.0, replay_id);
    assert!(replay_journal.is_file());
    let input = data.0.join("replay-inputs").join(format!("{replay_id}.sbrec"));
    assert!(input.is_file());
    assert_eq!(
        call(&state, Method::PATCH, "/recordings/square", Some(json!({"name": "renamed"}))).await.0,
        StatusCode::OK
    );
    let (status, max_speed) = call(&state, Method::POST, &playback, Some(json!({ "speed": "max" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(max_speed["speed"], "max");
    assert_eq!(max_speed["speed_capped"], false);
    let end = ready["max_sim_time_us"].as_u64().unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if replay_snapshots.borrow_and_update().as_ref().is_some_and(|s| s.sim_time_us == end) {
                break;
            }
            replay_snapshots.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let (_, full_path) = call(&state, Method::GET, &path_route, None).await;
    // This capture starts at 25.598 s and its first moving leg starts at 28.394 s.
    let target = 29_000_000;
    let seek = Some(json!({"seek_sim_time_us": target}));
    let (status, positioned) = call(&state, Method::POST, &playback, seek.clone()).await;
    assert_eq!(status, StatusCode::OK, "{positioned}");
    assert_eq!(positioned["is_paused"], true);
    assert_eq!(positioned["can_seek"], true);
    let seek_time = positioned["sim_time_us"].as_u64().unwrap();
    assert!(seek_time > 0 && seek_time <= target, "{positioned}");
    let replay_state = format!("/sessions/{replay_id}/state");
    let (_, seek_state) = call(&state, Method::GET, &replay_state, None).await;
    let (_, earlier_path) = call(&state, Method::GET, &path_route, None).await;
    assert!(earlier_path["points"].as_array().unwrap().len() < full_path["points"].as_array().unwrap().len());
    let (status, at_start) =
        call(&state, Method::POST, &playback, Some(json!({"seek_sim_time_us": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{at_start}");
    assert_eq!(at_start["sim_time_us"], 0);
    let (status, out_of_range) =
        call(&state, Method::POST, &playback, Some(json!({"seek_sim_time_us": u64::MAX}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{out_of_range}");
    let (status, repeated) = call(&state, Method::POST, &playback, seek).await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    let (_, repeated_state) = call(&state, Method::GET, &replay_state, None).await;
    assert_eq!(repeated["sim_time_us"], seek_time);
    assert_eq!(repeated_state["machine"], seek_state["machine"]);
    let process = replay["simulator"]["process_id"].as_str().unwrap();
    let restart = format!("/processes/{process}/restart");
    assert_eq!(call(&state, Method::POST, &restart, None).await.0, StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let seen = replay_handle.process.seen();
            if seen.restarts == 1
                && seen.pid.is_some()
                && replay_handle.latest().is_some_and(|snapshot| snapshot.generation >= 2)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let (status, recovered_speed) = call(&state, Method::GET, &playback, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(recovered_speed["speed"], "max");
    assert_eq!(recovered_speed["sim_time_us"], seek_time);
    assert_eq!(recovered_speed["is_paused"], true);
    let (_, recovered_state) = call(&state, Method::GET, &replay_state, None).await;
    assert_eq!(recovered_state["machine"], seek_state["machine"]);
    assert_eq!(handle.process.seen().restarts, 0);
    let replay_request = json!({ "kind": "replay", "recording_id": "renamed", "speed": 0.1 });
    let mut extra_routes = Vec::new();
    for _ in 0..3 {
        let (status, view) = call(&state, Method::POST, "/sessions", Some(replay_request.clone())).await;
        assert_eq!(status, StatusCode::CREATED);
        extra_routes.push(format!("/sessions/{}", view["id"].as_str().unwrap()));
    }
    let (status, error) = call(&state, Method::POST, "/sessions", Some(replay_request.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "limit_reached");
    assert_eq!(error["details"]["max_replays"], 4);
    assert_eq!(std::fs::read_dir(data.0.join("replay-inputs")).unwrap().count(), 4);

    let replay_route = format!("/sessions/{replay_id}");
    assert_eq!(call(&state, Method::DELETE, &replay_route, None).await.0, StatusCode::NO_CONTENT);
    assert!(!replay_journal.exists());
    assert!(!input.exists());
    assert!(state.recordings.existing("renamed").is_ok());
    assert!(state.sessions.get(id).is_some());
    let (status, view) = call(&state, Method::POST, "/sessions", Some(replay_request)).await;
    assert_eq!(status, StatusCode::CREATED, "{view}");
    extra_routes.push(format!("/sessions/{}", view["id"].as_str().unwrap()));
    for route in extra_routes {
        assert_eq!(call(&state, Method::DELETE, &route, None).await.0, StatusCode::NO_CONTENT);
    }

    let stock_route = format!("{path}/workpieces");
    let (status, stock) = call(
        &state,
        Method::POST,
        &stock_route,
        Some(json!({
            "id":"stock", "shape":{"kind":"box", "size_mm":[5,5,5]}, "pitch_mm":0.5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stock}");
    let first_epoch = stock["epoch"].as_u64().unwrap();
    let reset_route = format!("{path}/reset");
    let request_keep = Some(json!({ "keep_workpieces": true }));
    assert_eq!(call(&state, Method::POST, &reset_route, request_keep).await.0, StatusCode::ACCEPTED);
    let (_, kept) = call(&state, Method::GET, &stock_route, None).await;
    assert_eq!(kept["items"][0]["epoch"], first_epoch);
    assert_eq!(call(&state, Method::POST, &reset_route, None).await.0, StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (_, value) = call(&state, Method::GET, &stock_route, None).await;
            if value["items"][0]["epoch"] == first_epoch + 1 {
                assert_eq!(value["items"][0]["id"], "stock");
                assert_eq!(value["items"][0]["bounds_max_mm"], stock["bounds_max_mm"]);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let live_tree = format!("{path}/kinematic_tree");
    let (_, original) = call(&state, Method::GET, &live_tree, None).await;
    let definition_route = format!("{path}/machine_definition");
    let (status, definition) = call(&state, Method::GET, &definition_route, None).await;
    assert_eq!(status, StatusCode::OK);
    let stored = state.library.read(MACHINE).unwrap();
    assert_eq!(
        serde_json::from_value::<bench_config::MachineDefinition>(definition).unwrap(),
        stored.definition
    );
    let initial = call(&state, Method::GET, &path, None).await.1;
    assert_eq!(initial["machine_revision"], stored.revision);
    let mut edited = stored.definition;
    edited.tree.links[0].origin.translation[0] += 12.0;
    let saved = state.library.replace(&edited, stored.revision).unwrap();
    assert_eq!(call(&state, Method::GET, &live_tree, None).await, (StatusCode::OK, original));
    let (_, definition) = call(&state, Method::GET, &definition_route, None).await;
    assert_ne!(serde_json::from_value::<bench_config::MachineDefinition>(definition).unwrap(), edited);
    let reload = format!("{path}/reload_definition");
    let (status, answer) = call(&state, Method::POST, &reload, None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let (status, tree) = call(&state, Method::GET, &live_tree, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_value::<bench_config::KinematicTreeDefinition>(tree).unwrap(), edited.tree);

    let (_, definition) = call(&state, Method::GET, &definition_route, None).await;
    assert_eq!(serde_json::from_value::<bench_config::MachineDefinition>(definition).unwrap(), edited);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (status, view) = call(&state, Method::GET, &path, None).await;
            assert_eq!(status, StatusCode::OK);
            if view["machine_revision"] == saved.revision {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let (_, stock_after_reload) = call(&state, Method::GET, &stock_route, None).await;
    assert_eq!(stock_after_reload["items"][0]["epoch"], first_epoch + 1);

    let journal = journal_path(&data.0, MACHINE);
    tokio::time::timeout(Duration::from_secs(5), async {
        while read_items(&journal).0.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(call(&state, Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&state, Method::GET, &path, None).await.0, StatusCode::NOT_FOUND);
    let stopped = std::fs::read(&journal).unwrap();

    let (status, restarted) = call(&state, Method::POST, "/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{restarted}");
    assert_eq!(restarted["id"], id);
    let (status, recovered) = call(&state, Method::GET, &live_tree, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_value::<bench_config::KinematicTreeDefinition>(recovered).unwrap(),
        edited.tree
    );
    let mut recovered_stock = state.sessions.get(id).unwrap().snapshots;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(epoch) = recovered_stock
                .borrow_and_update()
                .as_ref()
                .and_then(|snapshot| snapshot.workpiece.as_ref().map(|stock| stock.epoch))
            {
                assert_eq!(u64::from(epoch), first_epoch + 1);
                break;
            }
            recovered_stock.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(std::fs::read(&journal).unwrap().starts_with(&stopped));
    let discard = format!("{path}?discard_journal=true");
    assert_eq!(call(&state, Method::DELETE, &discard, None).await.0, StatusCode::NO_CONTENT);
    assert!(!journal.exists());
}
