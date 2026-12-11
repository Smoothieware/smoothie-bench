//! The `smoothie-bench` executable's live-board route with the real firmware (plan 03 step 3.14 item 2 through
//! the command line): `--simulate mill_3axis_300 --board` on an empty data folder starts board0, its own HTTP and
//! WebSocket ports answer, `$H` homes the machine in `GET /api/v1/sessions/live_mill_3axis_300/state`, an
//! killed simulator resumes with the original firmware, a clean interrupt stops both, and a second start
//! with no flags autostarts the board from its stored `board.toml` and verifies SD image write-back.
//! Ignored by default (needs the real firmware and the simulator executable, which
//! `cargo test --workspace` builds); run with `--ignored --nocapture`.
use bench_boards::card_images;
use bench_boards::harness::{http_answers, port_owner, ws_console};
use bench_config::board::{BoardDefinition, SdBacking};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
#[path = "live_cli/part.rs"]
mod part;
use part::{
    assert_live_clock_cap, assert_shutdown_order, board_clocks, get_json, homed, request, request_method,
    request_shutdown, request_with_deadline, signal_child_of, start, wait_for, wait_for_shutdown,
    x_actuator_totals,
};
#[path = "live_cli/part2.rs"]
mod part2;
use part2::observe_force_and_release;

#[path = "live_cli/cameras.rs"]
mod cameras;
#[path = "live_cli/homing.rs"]
mod homing;
#[path = "live_cli/probe_recovery.rs"]
mod probe_recovery;
#[path = "live_cli/session_lifecycle.rs"]
mod session_lifecycle;
#[path = "live_cli/shutdown.rs"]
mod shutdown;

fn firmware() -> PathBuf {
    std::env::var_os("BENCH_FIRMWARE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../out/firmware/smoothie-bench-firmware"),
        PathBuf::from,
    )
}

fn free_ports(count: u16, salt: u64) -> u16 {
    let mut seed = u64::from(std::process::id()) ^ salt;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + u16::try_from((seed >> 33) % 30_000).unwrap_or(0);
        if (0..count).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

fn request_json(port: u16, path: &str, body: Option<&str>) -> Option<serde_json::Value> {
    let response = request(port, path, body)?;
    let (head, body) = response.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200 ") {
        return None;
    }
    serde_json::from_str(body).ok()
}

fn request_with_headers(
    port: u16,
    path: &str,
    method: &str,
    body: Option<&str>,
    timeout: Duration,
    headers: &[(&str, &str)],
) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n").ok()?;
    for (header, value) in headers {
        write!(stream, "{header}: {value}\r\n").ok()?;
    }
    if let Some(body) = body {
        write!(stream, "Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()).ok()?;
    }
    write!(stream, "\r\n{}", body.unwrap_or_default()).ok()?;
    let mut text = String::new();
    stream.read_to_string(&mut text).ok()?;
    Some(text)
}

fn live_probe_pacing(mode: &str, feed: &str) {
    let data = std::env::temp_dir().join(format!("sb-live-probe-{mode}-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let template = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");
    fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
    let (api, base) = (free_ports(1, 0xc31), free_ports(2, 0xc32));
    let server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the board HTTP interface", Duration::from_secs(90), || http_answers(base));
    let pacing_path = "/api/v1/sessions/live_mill_3axis_300/probe_pacing";
    let selection = serde_json::to_string(mode).unwrap();
    let selected = request_method(api, pacing_path, "PUT", Some(&selection)).unwrap();
    assert!(selected.starts_with("HTTP/1.1 200 ") && selected.ends_with(&selection), "{selected}");
    let state_path = "/api/v1/sessions/live_mill_3axis_300/state";
    let before = get_json(api, state_path).expect("session state");
    let tool = &before["machine"]["tool"]["tip_mm"];
    let x = tool[0].as_f64().unwrap();
    // This template moves the part frame with the Y carriage and places it 100 mm below machine zero.
    let table_y = before["machine"]["axes"][1]["position"].as_f64().unwrap();
    let y = tool[1].as_f64().unwrap() - table_y;
    let z = tool[2].as_f64().unwrap();
    let stock = serde_json::json!({
        "id": "probe_stock", "name": "Probe stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [x - 4.0, y - 4.0, z + 93.0],
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
    });
    let created =
        request(api, "/api/v1/sessions/live_mill_3axis_300/workpieces", Some(&stock.to_string())).unwrap();
    assert!(created.starts_with("HTTP/1.1 201 "), "{created}");
    let recording = "/api/v1/sessions/live_mill_3axis_300/recording";
    let observer = if mode == "lockstep" {
        let started = request(api, recording, Some(r#"{"action":"start","name":"live_probe"}"#)).unwrap();
        assert!(started.starts_with("HTTP/1.1 204 "), "{started}");
        Some(observe_live_probe(api))
    } else {
        None
    };
    let command = format!("G38.2 Z-3 {feed}");
    let report = ws_console(base + 1, &[&command], Duration::from_mins(2));
    assert!(report.contains("[PRB:") && report.contains(":1]"), "firmware probe response {report:?}");
    let after = get_json(api, state_path).expect("state after probing");
    let new_z = after["machine"]["tool"]["tip_mm"][2].as_f64().unwrap();
    let travel = z - new_z;
    assert!(after["machine"]["probes"][0]["triggered"].as_bool().unwrap(), "{after}");
    let results_path = "/api/v1/sessions/live_mill_3axis_300/probe_results";
    wait_for("the firmware's first read timestamp", Duration::from_secs(5), || {
        get_json(api, results_path)
            .and_then(|rows| rows["items"][0]["timing"]["first_read_at_us"].as_u64())
            .is_some()
    });
    let rows = get_json(api, results_path).unwrap();
    assert_eq!(rows["pacing_mode"], mode);
    let hit = &rows["items"][0];
    assert_eq!(hit["index"], 0);
    assert_eq!(hit["is_contact"], true);
    assert_eq!(hit["body_id"], "probe_stock");
    let timing = &hit["timing"];
    assert_eq!(timing["pacing_mode"], mode);
    let from = timing["applied_from_us"].as_u64().unwrap();
    let until = timing["applied_until_us"].as_u64().unwrap();
    let due = hit["sim_time_us"].as_u64().unwrap();
    assert!(due <= from && from <= until, "{timing}");
    assert_eq!(timing["lateness_us"], until - due);
    let applied = timing["applied_at_us"].as_u64().unwrap();
    let read = timing["first_read_at_us"].as_u64().unwrap();
    assert!(from <= applied && applied <= until, "{timing}");
    assert!(applied <= read, "{timing}");
    if let Some(observer) = observer {
        let result = observer.join().unwrap();
        assert_eq!((result.index, result.timing.as_ref().unwrap().first_read_at_us), (0, Some(read)));
        let stopped = request(api, recording, Some(r#"{"action":"stop"}"#)).unwrap();
        assert!(stopped.starts_with("HTTP/1.1 204 "), "{stopped}");
        let stock_path = data.join("probe-stock.json");
        fs::write(&stock_path, stock.to_string()).unwrap();
        let bench = std::env::var_os("BENCH_TEST_SERVER")
            .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
        let replay = Command::new(bench.with_file_name("smoothie-bench-sim"))
            .arg("verify-inputs")
            .arg(data.join("recordings/live_probe.sbrec"))
            .arg("--data-dir")
            .arg(&data)
            .arg("--stock")
            .arg(&stock_path)
            .output()
            .unwrap();
        assert!(
            replay.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&replay.stdout),
            String::from_utf8_lossy(&replay.stderr)
        );
        println!("Live probe evidence replay: {}", String::from_utf8_lossy(&replay.stdout));
    }
    println!("{mode} probe due {due} µs, applied {applied} µs, first read {read} µs");
    let budget = timing["error_budget_mm"].as_f64().unwrap();
    if mode == "lockstep" {
        assert_eq!(from, until, "{timing}");
        assert!((0.96..=1.05).contains(&travel), "expected contact near 1 mm, traveled {travel}: {report:?}");
        assert!(budget <= 0.000_051, "{timing}");
    } else {
        assert!(from < until, "{timing}");
        assert!((budget - 2.0).abs() < 1e-9, "{timing}");
        assert!((0.96..=1.05 + budget).contains(&travel), "travel {travel} exceeded the budget: {timing}");
    }
    assert!((hit["position_mm"][2].as_f64().unwrap() - (z + 98.0)).abs() < 0.001);
    let timeline = get_json(api, "/api/v1/sessions/live_mill_3axis_300/playback/density").unwrap();
    assert!(
        timeline["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|marker| { marker["kind"] == "probe" && marker["sim_time_us"] == hit["sim_time_us"] }),
        "missing measured contact in the timeline: {timeline}"
    );
    let later = get_json(api, &format!("{results_path}?since_index=1")).unwrap();
    assert!(later["items"].as_array().unwrap().is_empty());
    let csv = request(api, &format!("{results_path}.csv"), None).unwrap();
    assert!(
        csv.starts_with("HTTP/1.1 200 ")
            && csv.contains("applied_from_us,applied_until_us,lateness_us")
            && csv.contains(&format!("\"probe_stock\",{mode},{from},{until},")),
        "{csv}"
    );
    assert!(csv.contains("applied_at_us,first_read_at_us") && csv.contains(&format!(",{applied},{read},")));
    let clear = request_method(api, results_path, "DELETE", None).unwrap();
    assert!(clear.starts_with("HTTP/1.1 204 "), "{clear}");
    assert!(get_json(api, results_path).unwrap()["items"].as_array().unwrap().is_empty());
    println!("Pinned firmware reported {mode} contact after {travel:.5} mm with timing {timing}: {report:?}");
    drop(server);
    let _ = fs::remove_dir_all(data);
}

fn observe_live_probe(api: u16) -> std::thread::JoinHandle<bench_types::api::ProbeResult> {
    use bench_types::api::{ClientMessage, ServerMessage, Topic};
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let (ready, subscribed) = std::sync::mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            tokio::time::timeout(Duration::from_mins(2), async {
                let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{api}/api/v1/ws")).await.unwrap();
                let hello = ClientMessage::Hello { client: "live-probe-test".into(), api_version: 1 };
                socket.send(Message::Text(serde_json::to_string(&hello).unwrap())).await.unwrap();
                let subscribe = ClientMessage::Subscribe {
                    id: "probe".into(), topics: vec![Topic::ProbeResults { session_id: "live_mill_3axis_300".into() }],
                };
                let mut previous_seq = 0;
                while let Some(frame) = socket.next().await {
                    let Message::Text(text) = frame.unwrap() else { continue };
                    match serde_json::from_str::<ServerMessage>(&text).unwrap() {
                        ServerMessage::Welcome { .. } => {
                            socket.send(Message::Text(serde_json::to_string(&subscribe).unwrap())).await.unwrap();
                        }
                        ServerMessage::Subscribed { .. } => ready.send(()).unwrap(),
                        ServerMessage::ProbeResult { seq, result, .. } => {
                            assert_eq!(seq, previous_seq + 1);
                            previous_seq = seq;
                            assert_eq!(result.index, 0);
                            if result.timing.as_ref().is_some_and(|timing| timing.first_read_at_us.is_some()) {
                                println!("Probe subscription delivered firmware first-read evidence in update {seq}");
                                return result;
                            }
                        }
                        ServerMessage::Error { error, .. } => panic!("{error:?}"),
                        _ => {}
                    }
                }
                panic!("probe subscription closed before the firmware first-read evidence arrived")
            }).await.expect("probe subscription reports firmware evidence")
        })
    });
    subscribed.recv_timeout(Duration::from_secs(5)).unwrap();
    thread
}

#[test]
#[ignore = "needs the real firmware"]
fn live_firmware_restart_reasserts_only_the_final_level_of_an_unread_pulse_burst() {
    use bench_wire::event::BenchEventKind;
    use bench_wire::replay::{replay, ReplayMode};
    use bench_wire::sbrec::{self, entry};
    let data = std::env::temp_dir().join(format!("sb-restart-burst-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let template = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");
    fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
    let (api, base) = (free_ports(1, 0xe19), free_ports(2, 0xe20));
    let server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    let session = "/api/v1/sessions/live_mill_3axis_300";
    let inputs = format!("{session}/inputs");
    let recording_path = format!("{session}/recording");
    let pin_path = format!("{inputs}/board0/PD0");
    let firmware_path = "/api/v1/processes/fw_board0";
    let pin = bench_types::PinIndex(48);
    let read_input =
        || get_json(api, &inputs)?["items"].as_array()?.iter().find(|item| item["pin"] == "PD0").cloned();
    wait_for("initial X endstop and firmware HTTP", Duration::from_secs(90), || {
        read_input().is_some() && http_answers(base)
    });
    let idle = u8::try_from(read_input().unwrap()["level"].as_u64().unwrap()).unwrap();
    let forced = 1 - idle;
    let set = |level: u8| {
        let json = format!(r#"{{"level":{level}}}"#);
        let response = request_method(api, &pin_path, "PUT", Some(&json)).unwrap();
        assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    };
    let read_level = |level: u8| {
        get_json(api, &format!("{session}/state")).and_then(|state| {
            state["machine"]["inputs"].as_array()?.iter().find(|input| input["input_id"] == "x_min")?
                ["firmware_read"]
                .as_bool()
        }) == Some(level == 1)
    };
    let response =
        request(api, &recording_path, Some(r#"{"action":"start","name":"restart_burst"}"#)).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    set(forced);
    let _ = ws_console(base + 1, &["M119"], Duration::from_secs(5));
    wait_for("firmware to read the first level", Duration::from_secs(10), || read_level(forced));
    let old_pid = get_json(api, firmware_path).unwrap()["pid"].as_u64().unwrap();
    signal_child_of(&server.0, old_pid, libc::SIGSTOP);
    wait_for("the test firmware process to stop before queuing the burst", Duration::from_secs(2), || {
        fs::read_to_string(format!("/proc/{old_pid}/status"))
            .is_ok_and(|status| status.lines().any(|line| line.starts_with("State:\tT")))
    });
    let burst: Vec<u8> = (0..41).map(|edge| if edge % 2 == 0 { idle } else { forced }).collect();
    for level in &burst {
        set(*level);
    }
    signal_child_of(&server.0, old_pid, libc::SIGKILL);
    wait_for(
        "the replacement firmware to start with PD0 still user-controlled",
        Duration::from_secs(90),
        || {
            get_json(api, firmware_path)
                .and_then(|process| process["pid"].as_u64())
                .is_some_and(|pid| pid != old_pid)
                && read_input().is_some_and(|input| input["level"] == idle && input["source"] == "user")
                && http_answers(base)
        },
    );
    let _ = ws_console(base + 1, &["M119"], Duration::from_secs(5));
    wait_for("the replacement firmware to read the final desired level", Duration::from_secs(10), || {
        read_level(idle)
    });
    let response = request(api, &recording_path, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    let path = data.join("recordings/restart_burst.sbrec");
    let recording = sbrec::read(fs::File::open(path).unwrap()).unwrap();
    assert!(!recording.lossy);
    let decoded = replay(&recording, ReplayMode::AsFastAsPossible);
    let inputs: Vec<_> = decoded.recorded_returns.iter().filter(|input| input.pin == pin.0).collect();
    let old_generation = inputs.first().unwrap().generation;
    let new_generation = inputs.last().unwrap().generation;
    assert!(new_generation > old_generation, "{inputs:?}");
    let previous = inputs
        .iter()
        .filter(|input| input.generation == old_generation)
        .map(|input| input.level)
        .collect::<Vec<_>>();
    assert_eq!(previous, std::iter::once(forced).chain(burst).collect::<Vec<_>>());
    assert!(inputs
        .iter()
        .filter(|input| input.generation == new_generation)
        .all(|input| input.level == idle));
    let first_new_return = recording
        .entries
        .iter()
        .position(|e| e.generation == new_generation && e.kind == entry::TO_FIRMWARE)
        .unwrap();
    let new_start = recording
        .entries
        .iter()
        .position(|e| e.generation == new_generation && e.kind == entry::GENERATION_START)
        .unwrap();
    let old_end = recording
        .entries
        .iter()
        .position(|e| e.generation == old_generation && e.kind == entry::GENERATION_END)
        .unwrap();
    assert!(old_end < new_start && new_start < first_new_return);
    let observations = decoded
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            BenchEventKind::InputObservation(observation) if observation.pin == pin => {
                Some((event.generation, observation))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        observations.iter().all(|(gen, observation)| *gen != new_generation || observation.level == idle),
        "commands queued for the stopped process must not reach its replacement: {observations:?}"
    );
    assert_eq!(
        observations
            .iter()
            .filter(|(gen, observation)| *gen == old_generation && !observation.first_read)
            .count(),
        1
    );
    assert!(observations.iter().any(|(gen, observation)| *gen == new_generation
        && observation.first_read
        && observation.level == idle));
    println!("Captured 41 ordered PD0 transitions on stopped generation {old_generation}; generation {new_generation} applied and read the retained level {idle}");
    drop(server);
    let _ = fs::remove_dir_all(data);
}

#[test]
#[ignore = "needs the real firmware"]
fn live_input_override_is_read_by_firmware_and_release_restores_the_model() {
    let data = std::env::temp_dir().join(format!("sb-input-cli-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let template = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");
    fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
    let (api, base) = (free_ports(1, 0xa13), free_ports(2, 0xb0c));
    let server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    let inputs = "/api/v1/sessions/live_mill_3axis_300/inputs";
    let pin = format!("{inputs}/board0/PD0");
    let state_path = "/api/v1/sessions/live_mill_3axis_300/state";
    wait_for("the board declarations and HTTP interface", Duration::from_secs(90), || {
        http_answers(base)
            && get_json(api, state_path)
                .is_some_and(|snapshot| snapshot["session"]["boards"][0]["phase"] == "running")
    });
    let read_input = || {
        let response = get_json(api, inputs)?;
        response["items"].as_array()?.iter().find(|item| item["pin"] == "PD0").cloned()
    };
    let baseline = read_input().expect("bench-driven X endstop");
    assert_eq!(baseline["source"], "model");
    let forced = 1 - baseline["level"].as_u64().unwrap();
    let invalid = request_method(api, &pin, "PUT", Some(r#"{"level":2}"#)).unwrap();
    assert!(invalid.starts_with("HTTP/1.1 422 "), "{invalid}");
    let missing =
        request_method(api, &format!("{inputs}/board0/PA0"), "PUT", Some(r#"{"level":1}"#)).unwrap();
    assert!(missing.starts_with("HTTP/1.1 404 ") && missing.contains("input_not_found"), "{missing}");
    let change = request_method(api, &pin, "PUT", Some(&format!(r#"{{"level":{forced}}}"#))).unwrap();
    assert!(change.starts_with("HTTP/1.1 204 "), "{change}");
    let active = read_input().expect("forced state");
    assert_eq!(active["source"], "user");
    assert_eq!(active["level"], forced);
    let console = ws_console(base + 1, &["M119"], Duration::from_secs(5));
    wait_for("firmware to read the forced X endstop", Duration::from_secs(10), || {
        get_json(api, state_path)
            .and_then(|state| {
                state["machine"]["inputs"]
                    .as_array()?
                    .iter()
                    .find(|input| input["input_id"] == "x_min")
                    .cloned()
            })
            .is_some_and(|input| input["firmware_read"] == (forced == 1))
    });
    let state = get_json(api, state_path).unwrap();
    assert!(state["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|warning| warning["code"] == "INPUT_USER_OVERRIDE"));
    let firmware_idle = request_method(api, &format!("{pin}/firmware_idle"), "PUT", None).unwrap();
    assert!(firmware_idle.starts_with("HTTP/1.1 204 "), "{firmware_idle}");
    let idle = read_input().expect("firmware ownership");
    assert_eq!(idle["source"], "firmware");
    assert!(idle["level"].is_null());
    wait_for("the firmware release to clear the forced read", Duration::from_secs(10), || {
        get_json(api, state_path)
            .and_then(|state| {
                state["machine"]["inputs"]
                    .as_array()?
                    .iter()
                    .find(|input| input["input_id"] == "x_min")
                    .cloned()
            })
            .is_some_and(|input| input["firmware_read"].is_null())
    });
    let released = request_method(api, &pin, "DELETE", None).unwrap();
    assert!(released.starts_with("HTTP/1.1 204 "), "{released}");
    let after = read_input().expect("model state restored");
    assert_eq!(after["source"], "model");
    assert_eq!(after["level"], baseline["level"]);
    println!("The real firmware read forced PD0={forced} through the live input API, then the model took control again: {console:?}");
    let session = "/api/v1/sessions/live_mill_3axis_300";
    let recorder = format!("{session}/recording");
    let response = request(api, &recorder, Some(r#"{"action":"start","name":"firmware_idle"}"#)).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    let input_stream = observe_force_and_release(api);
    let y_pin = format!("{inputs}/board0/PI1");
    let read_y = || {
        get_json(api, state_path).and_then(|state| {
            state["machine"]["inputs"]
                .as_array()?
                .iter()
                .find(|input| input["input_id"] == "y_min")
                .map(|input| input["firmware_read"].clone())
        })
    };
    let response = request_method(api, &y_pin, "PUT", Some(r#"{"level":0}"#)).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    wait_for("firmware to read forced PI1 low", Duration::from_secs(10), || {
        read_y() == Some(serde_json::Value::Bool(false))
    });
    let low = ws_console(base + 1, &["M119"], Duration::from_secs(5));
    assert!(low.to_ascii_lowercase().contains("y_min:0"), "{low:?}");
    let response = request_method(api, &format!("{y_pin}/firmware_idle"), "PUT", None).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    wait_for("PI1 release to be applied", Duration::from_secs(10), || {
        read_y() == Some(serde_json::Value::Null)
    });
    input_stream.join().unwrap();
    let idle = ws_console(base + 1, &["M119"], Duration::from_secs(5));
    assert!(idle.to_ascii_lowercase().contains("y_min:1"), "{idle:?}");
    let response = request(api, &recorder, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    let recording =
        bench_wire::sbrec::read(fs::File::open(data.join("recordings/firmware_idle.sbrec")).unwrap())
            .unwrap();
    let decoded = bench_wire::replay::replay(&recording, bench_wire::replay::ReplayMode::AsFastAsPossible);
    let y_index = bench_types::PinIndex::from_name("PI1").unwrap();
    let commands = decoded.recorded_returns.iter().filter(|input| input.pin == y_index.0).collect::<Vec<_>>();
    assert_eq!(commands.iter().map(|input| input.level).collect::<Vec<_>>(), vec![0, 2]);
    assert!(decoded.events.iter().any(|event| matches!(&event.kind,
        bench_wire::event::BenchEventKind::InputObservation(observation)
            if observation.pin == y_index && observation.level == 2 && !observation.first_read
                && observation.requested_at.0 == commands[1].at_us)));
    println!("Firmware idle release restored PI1 from {low:?} to {idle:?}; recording retained level 2 and its application receipt");
    drop(server);
    let _ = fs::remove_dir_all(data);
}

struct TestServer(Child);
