//! Part of `live_cli`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// GET `path` on the API; the JSON body, or `None` while the server is not answering.
pub(super) fn get_json(port: u16, path: &str) -> Option<serde_json::Value> {
    request_json(port, path, None)
}

pub(super) fn request(port: u16, path: &str, body: Option<&str>) -> Option<String> {
    let method = if body.is_some() { "POST" } else { "GET" };
    request_method(port, path, method, body)
}

pub(super) fn request_method(port: u16, path: &str, method: &str, body: Option<&str>) -> Option<String> {
    request_with_deadline(port, path, method, body, Duration::from_secs(3))
}

pub(super) fn request_with_deadline(
    port: u16,
    path: &str,
    method: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Option<String> {
    request_with_headers(port, path, method, body, timeout, &[])
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn live_probe_stops_at_a_virtual_workpiece() {
    live_probe_pacing("lockstep", "F60");
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn live_probe_lookahead_reports_a_firmware_time_interval() {
    live_probe_pacing("lookahead", "F1200");
}

pub(super) fn homed(state: &serde_json::Value) -> Vec<bool> {
    state["machine"]["axes"]
        .as_array()
        .map_or_else(Vec::new, |axes| axes.iter().map(|a| a["homed"].as_bool().unwrap_or(false)).collect())
}

pub(super) fn x_actuator_totals(state: &serde_json::Value) -> Option<(i64, u64, u64)> {
    let x = state["machine"]["actuators"].as_array()?.iter().find(|entry| entry["actuator"] == 0)?;
    Some((x["steps"].as_i64()?, x["forward_total"].as_u64()?, x["backward_total"].as_u64()?))
}

pub(super) fn board_clocks(api: u16, path: &str) -> (u64, u64) {
    let state = get_json(api, path).expect("live session state");
    let board = &state["session"]["boards"][0];
    (board["sim_time_us"].as_u64().unwrap(), board["granted_us"].as_u64().unwrap())
}

pub(super) fn assert_live_clock_cap(api: u16, path: &str, start: Instant, before: (u64, u64)) {
    let (sim_before, grant_before) = before;
    std::thread::sleep(Duration::from_secs(2));
    let (sim_after, grant_after) = board_clocks(api, path);
    let wall_us = u64::try_from(start.elapsed().as_micros()).unwrap();
    let tolerance_us = 250_000; // One grant window plus the API snapshot cadence.
    assert!(sim_after > sim_before, "live firmware clock stalled");
    assert!(sim_after - sim_before <= wall_us + tolerance_us, "firmware outpaced wall time");
    assert!(grant_after >= grant_before, "grant limit moved backward");
    assert!(grant_after - grant_before <= wall_us + tolerance_us, "grants outpaced wall time");
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            // SAFETY: this is the still-running child spawned and owned by this test.
            #[allow(unsafe_code)]
            unsafe {
                libc::kill(self.0.id() as i32, libc::SIGINT);
            }
            let _ = wait_for_shutdown(&mut self.0);
        }
    }
}

pub(super) fn start(data: &Path, api: u16, extra: &[String]) -> TestServer {
    let bench = std::env::var_os("BENCH_TEST_SERVER")
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
    let sim = bench.with_file_name("smoothie-bench-sim");
    assert!(sim.is_file(), "{} missing: build the workspace (cargo test --workspace)", sim.display());
    let child = Command::new(&bench)
        .arg("--port")
        .arg(api.to_string())
        .arg("--data-dir")
        .arg(data)
        .arg("--simulator-binary")
        .arg(&sim)
        .arg("--firmware")
        .arg(firmware())
        .args(extra)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("smoothie-bench starts");
    TestServer(child)
}

pub(super) fn request_shutdown(child: &Child) {
    let pid = i32::try_from(child.id()).unwrap();
    #[allow(unsafe_code)]
    let result = unsafe { libc::kill(pid, libc::SIGTERM) };
    assert_eq!(result, 0);
}

pub(super) fn wait_for_shutdown(child: &mut Child) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if let Some(status) = child.try_wait().unwrap() {
            return status.success();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

pub(super) fn signal_child_of(server: &Child, pid: u64, signal: i32) {
    let pid = i32::try_from(pid).unwrap();
    assert!(pid > 1);
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    assert_eq!(
        status.lines().find_map(|line| line.strip_prefix("PPid:")).map(str::trim),
        Some(server.id().to_string().as_str()),
        "only signal a child owned by the test server",
    );
    // SAFETY: the PID belongs to a child of this test's server.
    #[allow(unsafe_code)]
    let result = unsafe { libc::kill(pid, signal) };
    assert_eq!(result, 0);
}

pub(super) fn assert_shutdown_order(
    server: &mut Child,
    api: u16,
    renderer: u64,
    simulator: u64,
    firmware: u64,
) {
    // Hold each process briefly so the next stage cannot be missed between samples.
    let present = |pid| Path::new(&format!("/proc/{pid}")).exists();
    signal_child_of(server, simulator, libc::SIGSTOP);
    signal_child_of(server, renderer, libc::SIGSTOP);
    request_shutdown(server);
    wait_for("API listener shutdown", Duration::from_secs(5), || !http_answers(api));
    assert!(present(renderer) && present(simulator) && present(firmware));
    wait_for("firmware reaped first", Duration::from_secs(7), || !present(firmware));
    assert!(present(simulator) && present(renderer), "simulator and renderer must outlive firmware");
    signal_child_of(server, simulator, libc::SIGCONT);
    wait_for("simulator reaped before renderer", Duration::from_secs(5), || !present(simulator));
    assert!(present(renderer), "renderer must outlive the simulator");
    signal_child_of(server, renderer, libc::SIGCONT);
    assert!(wait_for_shutdown(server), "smoothie-bench stopped successfully");
    assert!(!present(simulator) && !present(firmware), "shutdown must reap simulator and firmware");
}

pub(super) fn wait_for(what: &str, limit: Duration, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !ready() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn strict_compatibility_holds_the_boot_configuration_until_the_board_restarts() {
    let data = std::env::temp_dir().join(format!("sb-strict-cli-{}", std::process::id()));
    std::fs::create_dir_all(data.join("machines")).unwrap();
    let template = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bench_config/templates/mill_3axis_300/machine.toml");
    fs::copy(&template, data.join("machines/mill_3axis_300.toml")).unwrap();
    let config = data.join("smoothie-bench.toml");
    fs::write(&config, "[session]\nstrict_compatibility = true\n").unwrap();
    let (api, base) = (free_ports(1, 0xa12), free_ports(2, 0xb0b));
    let server = start(
        &data,
        api,
        &["--config".into(), config.to_string_lossy().into(), "--board-port-base".into(), base.to_string()],
    );
    wait_for("the strict compatibility API", Duration::from_secs(10), || {
        get_json(api, "/api/v1/settings")
            .is_some_and(|state| state["session"]["strict_compatibility"] == true)
    });
    let create =
        request(api, "/api/v1/boards", Some(r#"{"machine_id":"mill_3axis_300","name":"Controller"}"#))
            .expect("create board response");
    assert!(create.starts_with("HTTP/1.1 201 "), "{create}");
    let board_config = data.join("fleet/board0/sd/config.ini");
    let original = fs::read_to_string(&board_config).expect("generated config");
    let mismatch = original.replace("probe_pin = PB10", "probe_pin = PB11");
    assert_ne!(original, mismatch);
    fs::write(&board_config, mismatch).unwrap();
    let started = request(api, "/api/v1/boards/board0/start", Some("{}")).expect("start response");
    assert!(started.starts_with("HTTP/1.1 202 "), "{started}");

    let session = "/api/v1/sessions/live_mill_3axis_300";
    let path = format!("{session}/state");
    let held = || {
        get_json(api, &path).is_some_and(|state| {
            state["session"]["state"] == "held"
                && state["session"]["hold_causes"]
                    .as_array()
                    .is_some_and(|causes| causes.iter().any(|c| c == "compatibility_blocked"))
                && state["session"]["boards"][0]["granted_us"] == 0
                && state["warnings"].as_array().is_some_and(|warnings| {
                    warnings.iter().any(|warning| {
                        warning["code"] == "session.config_incompatible"
                            && warning["message"].as_str().is_some_and(|message| message.contains("CFG_E020"))
                    })
                })
        })
    };
    wait_for("the live board held before its first grant", Duration::from_secs(15), held);
    let http_deadline = Instant::now() + Duration::from_secs(30);
    while !http_answers(base) {
        assert!(
            Instant::now() < http_deadline,
            "the held firmware HTTP interface on {base} did not answer: {:?}",
            get_json(api, "/api/v1/boards/board0/firmware_log")
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(held(), "firmware must still be held once HTTP answers");
    let report = get_json(api, &format!("{session}/compatibility")).expect("session compatibility");
    assert!(report["items"][0]["report"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["code"] == "CFG_E020"));
    fs::write(&board_config, original).unwrap();
    let restart_sim = request(api, "/api/v1/processes/sim_mill_3axis_300/restart", Some("{}")).unwrap();
    assert!(restart_sim.starts_with("HTTP/1.1 202 "), "{restart_sim}");
    wait_for(
        "the recovered simulator to still hold the original firmware generation",
        Duration::from_secs(15),
        || get_json(api, &path).is_some_and(|state| state["generation"].as_u64().unwrap_or(0) > 1) && held(),
    );
    let restart_board = request(api, "/api/v1/boards/board0/restart", Some("{}")).unwrap();
    assert!(restart_board.starts_with("HTTP/1.1 202 "), "{restart_board}");
    wait_for("the fixed firmware to receive grants after restart", Duration::from_secs(15), || {
        get_json(api, &path).is_some_and(|state| {
            state["session"]["state"] == "running"
                && state["session"]["boards"][0]["granted_us"].as_u64().unwrap_or(0) > 0
        })
    });
    println!("Strict compatibility held grants across simulator recovery and released them after firmware restarted");
    drop(server);
    let _ = fs::remove_dir_all(data);
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn explicit_board_stop_waits_for_backlogged_firmware_releases() {
    let data = std::env::temp_dir().join(format!("sb-stop-inputs-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let template = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml");
    fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
    let (api, base) = (free_ports(1, 0x441), free_ports(2, 0x442));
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
    let state_path = format!("{session}/state");
    let record_path = format!("{session}/recording");
    let firmware_path = "/api/v1/processes/fw_board0";
    wait_for("the generation-one board declarations", Duration::from_secs(90), || {
        get_json(api, &state_path).is_some_and(|state| state["session"]["boards"][0]["phase"] == "running")
    });
    let old_pid = get_json(api, firmware_path).unwrap()["pid"].as_u64().unwrap();
    let result = request(api, &record_path, Some(r#"{"action":"start","name":"stop_pressure"}"#)).unwrap();
    assert!(result.starts_with("HTTP/1.1 204 "), "{result}");

    let pin = format!("{session}/inputs/board0/PI1");
    signal_child_of(&server.0, old_pid, libc::SIGSTOP);
    let writes: Vec<u8> = (0..41).map(|index| (index % 2) as u8).collect();
    for level in &writes {
        let input = format!("{{\"level\":{level}}}");
        let result = request_method(api, &pin, "PUT", Some(&input)).unwrap();
        assert!(result.starts_with("HTTP/1.1 204 "), "{result}");
    }
    let timer = Instant::now();
    let stop = std::thread::spawn(move || request(api, "/api/v1/boards/board0/stop", Some("{}")));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!stop.is_finished(), "stop cannot complete while the board cannot acknowledge");
    signal_child_of(&server.0, old_pid, libc::SIGCONT);
    let stopped = stop.join().unwrap().unwrap();
    assert!(stopped.starts_with("HTTP/1.1 202 "), "{stopped}");
    assert!(!Path::new(&format!("/proc/{old_pid}")).exists());
    let result = request(api, &record_path, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(result.starts_with("HTTP/1.1 204 "), "{result}");

    let recording =
        bench_wire::sbrec::read(fs::File::open(data.join("recordings/stop_pressure.sbrec")).unwrap())
            .unwrap();
    let replay = bench_wire::replay::replay(&recording, bench_wire::replay::ReplayMode::AsFastAsPossible);
    let [drain] = replay.input_drains.as_slice() else { panic!("{:?}", replay.input_drains) };
    assert!(drain.applied && drain.release_count == 4, "{drain:?}");
    let target = bench_types::PinIndex::from_name("PI1").unwrap();
    let by_pin: Vec<_> =
        replay.recorded_returns.iter().filter(|row| row.pin == target.0).map(|row| row.level).collect();
    assert_eq!(by_pin, writes.iter().copied().chain([2]).collect::<Vec<_>>());
    let observed: Vec<_> = replay
        .events
        .iter()
        .filter_map(|event| match event.kind {
            bench_wire::event::BenchEventKind::InputObservation(observation)
                if observation.pin == target && !observation.first_read =>
            {
                Some(observation.level)
            }
            _ => None,
        })
        .collect();
    assert_eq!(observed, by_pin);
    println!(
        "Explicit stop took {:?} and recorded {drain:?}, after 41 firmware-applied PI1 writes",
        timer.elapsed()
    );

    let started = request(api, "/api/v1/boards/board0/start", Some("{}")).unwrap();
    assert!(started.starts_with("HTTP/1.1 202 "), "{started}");
    wait_for("the replacement firmware generation", Duration::from_secs(90), || {
        get_json(api, &state_path).is_some_and(|state| {
            let board = &state["session"]["boards"][0];
            board["phase"] == "running"
                && board["generation"].as_u64().is_some_and(|generation| generation > 1)
        })
    });
    assert_ne!(get_json(api, firmware_path).unwrap()["pid"], old_pid);
    let restored = request_method(api, &pin, "DELETE", None).unwrap();
    assert!(restored.starts_with("HTTP/1.1 204 "), "{restored}");
    wait_for("the replacement firmware console", Duration::from_secs(90), || http_answers(base));

    let snapshot = get_json(api, &state_path).unwrap();
    let tip = snapshot["machine"]["tool"]["tip_mm"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect::<Vec<_>>();
    let table_y = snapshot["machine"]["axes"][1]["position"].as_f64().unwrap();
    let stock = serde_json::json!({
        "id": "stop_replay_stock", "name": "Short probe fixture",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip[0] - 4.0, tip[1] - table_y - 4.0, tip[2] + 93.75],
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
    });
    let stock_file = data.join("strict-stock.json");
    fs::write(&stock_file, stock.to_string()).unwrap();
    let created = request(api, &format!("{session}/workpieces"), Some(&stock.to_string())).unwrap();
    assert!(created.starts_with("HTTP/1.1 201 "), "{created}");
    let selected =
        request_method(api, &format!("{session}/probe_pacing"), "PUT", Some(r#""lockstep""#)).unwrap();
    assert!(selected.starts_with("HTTP/1.1 200 "), "{selected}");
    let started = request(api, &record_path, Some(r#"{"action":"start","name":"stop_replay"}"#)).unwrap();
    assert!(started.starts_with("HTTP/1.1 204 "), "{started}");
    let report = ws_console(base + 1, &["G38.2 Z-1 F600"], Duration::from_mins(2));
    assert!(report.contains("[PRB:") && report.contains(":1]"), "{report}");
    let stopped = request(api, "/api/v1/boards/board0/stop", Some("{}")).unwrap();
    assert!(stopped.starts_with("HTTP/1.1 202 "), "{stopped}");
    let finished = request(api, &record_path, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(finished.starts_with("HTTP/1.1 204 "), "{finished}");
    let bench = std::env::var_os("BENCH_TEST_SERVER")
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
    let replay = Command::new(bench.with_file_name("smoothie-bench-sim"))
        .arg("verify-inputs")
        .arg(data.join("recordings/stop_replay.sbrec"))
        .arg("--data-dir")
        .arg(&data)
        .arg("--stock")
        .arg(&stock_file)
        .arg("--strict-packet-position")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&replay.stdout);
    assert!(replay.status.success(), "{output}\n{}", String::from_utf8_lossy(&replay.stderr));
    let summary: serde_json::Value = serde_json::from_str(output.lines().last().unwrap()).unwrap();
    assert_eq!(summary["recorded_transitions"], 1, "{output}");
    println!("Exact input replay after the replacement board's explicit stop: {output}");

    let started = request(api, "/api/v1/boards/board0/start", Some("{}")).unwrap();
    assert!(started.starts_with("HTTP/1.1 202 "), "{started}");
    wait_for("the third firmware generation", Duration::from_secs(90), || {
        get_json(api, &state_path).is_some_and(|state| {
            let board = &state["session"]["boards"][0];
            board["phase"] == "running" && board["generation"] == 3
        })
    });
    let unresponsive_pid = get_json(api, firmware_path).unwrap()["pid"].as_u64().unwrap();
    let started =
        request(api, &record_path, Some(r#"{"action":"start","name":"stop_unconfirmed"}"#)).unwrap();
    assert!(started.starts_with("HTTP/1.1 204 "), "{started}");
    signal_child_of(&server.0, unresponsive_pid, libc::SIGSTOP);
    let stopped =
        request_with_deadline(api, "/api/v1/boards/board0/stop", "POST", Some("{}"), Duration::from_secs(8))
            .unwrap();
    assert!(stopped.starts_with("HTTP/1.1 202 "), "{stopped}");
    assert!(!Path::new(&format!("/proc/{unresponsive_pid}")).exists());
    let finished = request(api, &record_path, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(finished.starts_with("HTTP/1.1 204 "), "{finished}");
    let recorded_path = data.join("recordings/stop_unconfirmed.sbrec");
    let recording = bench_wire::sbrec::read(fs::File::open(&recorded_path).unwrap()).unwrap();
    let decoded = bench_wire::replay::replay(&recording, bench_wire::replay::ReplayMode::AsFastAsPossible);
    let [drain] = decoded.input_drains.as_slice() else { panic!("{:?}", decoded.input_drains) };
    assert_eq!((drain.generation, drain.release_count, drain.applied), (3, 4, false));
    let replay = Command::new(bench.with_file_name("smoothie-bench-sim"))
        .arg("verify-inputs")
        .arg(recorded_path)
        .arg("--data-dir")
        .arg(&data)
        .arg("--stock")
        .arg(stock_file)
        .arg("--strict-packet-position")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&replay.stdout);
    assert_eq!(replay.status.code(), Some(2), "{output}");
    let error: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(error["code"], "replay.reference_unavailable", "{error}");
    assert_eq!(error["message"], "unconfirmed final input release on board 0 generation 3", "{error}");
    println!("Exact input replay rejected the unacknowledged stop: {error}");
    drop(server);
    let _ = fs::remove_dir_all(data);
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn pinned_firmware_homes_seeded_positions_with_held_endstop_edges() {
    let data = std::env::temp_dir().join(format!("sb-seeded-home-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let template = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml");
    let definition = template.replace(
        "[power_on]",
        "[power_on]\nseeded_actuator_positions = { seed = 7, ranges = [[0, 2.0, 4.0], [1, 2.0, 4.0], [2, -4.0, -2.0]] }",
    );
    fs::write(data.join("machines/mill_3axis_300.toml"), definition).unwrap();
    let (api, base) = (free_ports(1, 0x681), free_ports(2, 0x682));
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
    let state_path = format!("{session}/state");
    let recording = format!("{session}/recording");
    wait_for("the running board and firmware HTTP port", Duration::from_secs(90), || {
        get_json(api, &state_path).is_some_and(|state| state["session"]["boards"][0]["phase"] == "running")
            && http_answers(base)
    });
    let before = get_json(api, &state_path).unwrap();
    let initial = before["machine"]["axes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|axis| axis["position"].as_f64().unwrap())
        .collect::<Vec<_>>();
    for (value, range) in initial.iter().zip([2.0..4.0, 2.0..4.0, -4.0..-2.0]) {
        assert!(range.contains(value), "{initial:?}");
    }
    let started = request(api, &recording, Some(r#"{"action":"start","name":"seeded_home"}"#)).unwrap();
    assert!(started.starts_with("HTTP/1.1 204 "), "{started}");
    // The generated config defaults to GRBL mode, where G28 parks and $H homes.
    let console = ws_console(base + 1, &["$H", "M114.2"], Duration::from_mins(5));
    assert!(!console.contains("ALARM") && !console.contains("ERROR"), "{console}");
    let coordinates =
        console.lines().find_map(|line| line.split_once("MCS:")).unwrap_or_else(|| panic!("{console}")).1;
    let reported = coordinates
        .split_whitespace()
        .map(|field| field.split_once(':').unwrap().1.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(reported.len(), 3, "{console}");
    wait_for("the simulator to observe all three slow endstop crossings", Duration::from_secs(5), || {
        get_json(api, &state_path).is_some_and(|state| {
            state["machine"]["axes"]
                .as_array()
                .is_some_and(|axes| axes.len() == 3 && axes.iter().all(|axis| axis["homed"] == true))
        })
    });
    let after = get_json(api, &state_path).unwrap();
    let axes = after["machine"]["axes"].as_array().unwrap();
    let step = 1.0 / 400.0;
    for (axis, reported) in axes.iter().zip(reported) {
        let firmware_frame = axis["firmware_position"].as_f64().unwrap();
        let physical = axis["position"].as_f64().unwrap();
        assert!(
            reported.abs() <= step && (firmware_frame - reported).abs() <= step + 1e-8,
            "{axis} vs {reported}"
        );
        assert!(physical.abs() <= 10.0 * 0.01005 + step, "{axis}");
    }
    // Every held endstop edge is also an endstop result with its lockstep timing (three axes, three edges each).
    let results = get_json(api, &format!("{session}/probe_results?since_index=0")).unwrap();
    let endstops = results["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["source"] == "endstop")
        .collect::<Vec<_>>();
    assert_eq!(endstops.len(), 9, "{results}");
    assert!(endstops.iter().all(|row| row["timing"]["pacing_mode"] == "lockstep"), "{results}");
    let stopped = request(api, &recording, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(stopped.starts_with("HTTP/1.1 204 "), "{stopped}");
    let path = data.join("recordings/seeded_home.sbrec");
    let recording = bench_wire::sbrec::read(fs::File::open(&path).unwrap()).unwrap();
    let decoded = bench_wire::replay::replay(&recording, bench_wire::replay::ReplayMode::AsFastAsPossible);
    use bench_wire::event::BenchEventKind::{HomingCycle, InputObservation};
    assert!(decoded.events.iter().any(|event| matches!(event.kind, HomingCycle {
        motion: Some(motion), .. } if motion.backing_off)));
    let held_edges = decoded.recorded_returns.iter().filter(|row| row.held_event.is_some()).count();
    assert_eq!(held_edges, 9);
    let mut max_application_delay = 0;
    let mut max_read_delay = 0;
    for pin_name in ["PD0", "PI1", "PH15"] {
        let pin = bench_types::PinIndex::from_name(pin_name).unwrap();
        let observed = decoded
            .events
            .iter()
            .filter_map(|event| match event.kind {
                InputObservation(observation) if observation.pin == pin && observation.level == 1 => {
                    Some(observation)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let applications = observed.iter().filter(|row| !row.first_read).collect::<Vec<_>>();
        assert_eq!(applications.len(), 2, "{pin_name}: {observed:?}");
        for application in applications {
            let read = observed
                .iter()
                .find(|row| row.first_read && row.command_id == application.command_id)
                .unwrap_or_else(|| panic!("{pin_name}: {observed:?}"));
            let delay = application.observed_at.0.checked_sub(application.requested_at.0).unwrap();
            let read_delay = read.observed_at.0.checked_sub(application.observed_at.0).unwrap();
            assert!(delay <= 50, "{pin_name}: {application:?}");
            assert!(read_delay <= 10_000, "{pin_name}: {application:?}, {read:?}");
            max_application_delay = max_application_delay.max(delay);
            max_read_delay = max_read_delay.max(read_delay);
        }
    }
    let bench = std::env::var_os("BENCH_TEST_SERVER")
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
    let replay = Command::new(bench.with_file_name("smoothie-bench-sim"))
        .arg("verify-inputs")
        .arg(path)
        .arg("--data-dir")
        .arg(&data)
        .arg("--strict-packet-position")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&replay.stdout);
    assert!(replay.status.success(), "{output}\n{}", String::from_utf8_lossy(&replay.stderr));
    let summary: serde_json::Value = serde_json::from_str(output.lines().last().unwrap()).unwrap();
    assert_eq!(summary["recorded_transitions"], 9, "{output}");
    println!("Seeded homing from {initial:?} to {axes:?}: maximum application delay {max_application_delay} µs, first read delay {max_read_delay} µs. Exact replay: {output}");
    drop(server);
    let _ = fs::remove_dir_all(data);
}
