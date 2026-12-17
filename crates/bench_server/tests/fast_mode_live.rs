//! Fast board emulation through the `smoothie-bench` executable (plan 31): `--simulate mill_3axis_300 --board`
//! starts board0 on the real firmware; `PATCH /api/v1/settings {"boards":{"emulation":"fast"}}` restarts it as a
//! fast board without restarting the server; `$H` homes it against the simulator's endstops, moves land at the
//! commanded position in the simulator's machine state, the board status reports `"emulation":"fast"`; switching
//! back restarts it on the firmware.
//!
//! Ignored by default: needs the real firmware, the simulator and the fast board executables next to the server
//! (`cargo test --workspace` builds them; `BENCH_FIRMWARE` overrides the firmware). Run with
//! `--ignored --nocapture`.
use bench_boards::harness::{http_answers, port_owner, ws_console};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const SESSION: &str = "/api/v1/sessions/live_mill_3axis_300";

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

/// `METHOD path` with an optional JSON body; the whole response text.
fn request(port: u16, method: &str, path: &str, body: Option<&str>) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_mins(1))).ok()?;
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n").ok()?;
    if let Some(body) = body {
        write!(stream, "Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()).ok()?;
    }
    write!(stream, "\r\n{}", body.unwrap_or_default()).ok()?;
    let mut text = String::new();
    stream.read_to_string(&mut text).ok()?;
    Some(text)
}

fn get_json(port: u16, path: &str) -> Option<serde_json::Value> {
    let response = request(port, "GET", path, None)?;
    let (head, body) = response.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200 ").then(|| serde_json::from_str(body).ok()).flatten()
}

fn wait_for(what: &str, limit: Duration, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !ready() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The server child, interrupted (and so its boards and simulator stopped) when the test ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            // SAFETY: the still-running child spawned and owned by this test.
            #[allow(unsafe_code)]
            unsafe {
                libc::kill(i32::try_from(self.0.id()).unwrap(), libc::SIGINT);
            }
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end && matches!(self.0.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The board status of board0.
fn board_status(api: u16) -> Option<serde_json::Value> {
    get_json(api, "/api/v1/boards/board0/status")
}

/// Commanded and simulated machine positions of the X, Y, Z axes.
fn axes(api: u16) -> Vec<(f64, bool)> {
    let state = get_json(api, &format!("{SESSION}/state")).expect("session state");
    state["machine"]["axes"]
        .as_array()
        .expect("axes")
        .iter()
        .map(|axis| (axis["firmware_position"].as_f64().unwrap_or(f64::NAN), axis["homed"] == true))
        .collect()
}

/// `$H`, then moves to X30 Y15 Z-4 through the WebSocket console like a host program would; checks the answer
/// (`M114.2`) and the simulator's machine state, prints the wall time.
fn home_and_move(api: u16, base: u16, mode: &str) -> u128 {
    let begin = Instant::now();
    let console = ws_console(
        base + 1,
        &["$H", "G90 G0 X20 Y15 Z-4", "G1 X30 F1200", "M400", "M114.2"],
        Duration::from_mins(2),
    );
    println!("{mode} CONSOLE {console}");
    assert!(!console.contains("ALARM") && !console.contains("error"), "{mode}: {console}");
    let mut seen = Vec::new();
    wait_for(&format!("the simulator to see the {mode} board's moves"), Duration::from_secs(20), || {
        seen = axes(api);
        let a = &seen;
        // `mill_3axis_300` puts its X and Y endstops exactly at the frame (trigger 0.0, joint limit 0.0): both the
        // firmware and the fast board stop a homing approach at their next 10 ms endstop poll, so the steps run
        // past the trigger are lost against the frame and every later position is short by that overshoot, 0 to
        // 0.1 mm (the 10 mm/s slow rate; seen 0.01 on the firmware, 0 and 0.035 on the fast board). The boards' own
        // positions (M114.2 below) are exact.
        let near = |value: f64, target: f64| (value - target).abs() <= 0.1 + 1e-6;
        let done = a.len() == 3
            && a.iter().all(|(_, homed)| *homed)
            && near(a[0].0, 30.0)
            && near(a[1].0, 15.0)
            && near(a[2].0, -4.0);
        if !done && begin.elapsed() > Duration::from_secs(15) {
            println!("{mode} axes (firmware position, homed): {seen:?}");
        }
        done
    });
    let wall_ms = begin.elapsed().as_millis();
    println!("BENCH home_and_move {mode} wall_ms={wall_ms}");
    let mcs = console.lines().find_map(|l| l.split_once("MCS:")).unwrap_or_else(|| panic!("{console}")).1;
    assert!(
        mcs.contains("X:30.0000") && mcs.contains("Y:15.0000") && mcs.contains("Z:-4.0000"),
        "{mode}: {console}"
    );
    wall_ms
}

/// The packet total of the server's last `Ingest` summary line.
fn ingest_packets(log: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(log).ok()?;
    text.lines().rev().find_map(|line| line.split_once(" packets=")?.1.split(' ').next()?.parse().ok())
}

/// Packets per second the board sends while nothing runs, over 6 s of the server's ingest summaries.
fn idle_packets_per_second(log: &std::path::Path) -> f64 {
    std::thread::sleep(Duration::from_secs(2));
    let before = ingest_packets(log).expect("an ingest summary");
    let begin = Instant::now();
    std::thread::sleep(Duration::from_secs(6));
    let after = ingest_packets(log).expect("an ingest summary");
    (after - before) as f64 / begin.elapsed().as_secs_f64()
}

/// A small aluminium block just under the tool tip (the placement of the live probe test in `live_cli`), so a
/// 1 mm `G38.2` from the current height touches it.
fn place_stock_under_the_tool(api: u16) {
    let snapshot = get_json(api, &format!("{SESSION}/state")).expect("session state");
    let tip: Vec<f64> = snapshot["machine"]["tool"]["tip_mm"]
        .as_array()
        .expect("tip")
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let table_y = snapshot["machine"]["axes"][1]["position"].as_f64().expect("table");
    let stock = serde_json::json!({
        "id": "fast_mode_probe_stock", "name": "Probe block",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip[0] - 4.0, tip[1] - table_y - 4.0, tip[2] + 93.75],
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
    });
    let created = request(api, "POST", &format!("{SESSION}/workpieces"), Some(&stock.to_string())).unwrap();
    assert!(created.starts_with("HTTP/1.1 201 "), "{created}");
}

/// Probes 1 mm down from the current height; returns the contact Z of `[PRB:x,y,z:1]`.
fn probe(base: u16, mode: &str) -> f64 {
    let begin = Instant::now();
    let report = ws_console(base + 1, &["G91", "G38.2 Z-1 F600", "G90"], Duration::from_mins(2));
    println!("{mode} PROBE {report}");
    let fields = report
        .split_once("[PRB:")
        .and_then(|(_, rest)| rest.split_once(']'))
        .unwrap_or_else(|| panic!("{mode}: no probe report: {report}"))
        .0;
    assert!(fields.ends_with(":1"), "{mode}: the probe did not touch: {report}");
    let z = fields.split(',').nth(2).and_then(|v| v.split(':').next()).and_then(|v| v.parse().ok()).unwrap();
    println!("BENCH probe {mode} wall_ms={} z={z}", begin.elapsed().as_millis());
    z
}

#[test]
#[ignore = "needs the real firmware, the simulator and the fast board"]
fn switching_to_fast_restarts_the_board_and_the_simulator_follows_it() {
    let bench = PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench"));
    let sim = bench.with_file_name("smoothie-bench-sim");
    let fast = bench.with_file_name("smoothie-bench-fastboard");
    assert!(sim.is_file() && fast.is_file(), "build the workspace: {} {}", sim.display(), fast.display());
    let data = std::env::temp_dir().join(format!("sb-fast-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    // Start 2 to 4 mm from the switches (like the seeded homing test), so homing at live speed stays short.
    let template = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml").replace(
        "[power_on]",
        "[power_on]\nseeded_actuator_positions = { seed = 7, ranges = [[0, 2.0, 4.0], [1, 2.0, 4.0], [2, -4.0, -2.0]] }",
    );
    std::fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
    let (api, base) = (free_ports(1, 0xfa51), free_ports(2, 0xfa52));
    let server = Server(
        Command::new(&bench)
            .args(["--port", &api.to_string(), "--data-dir"])
            .arg(&data)
            // Its own settings file: the emulation PATCHes below are saved, never into the user's file.
            .arg("--config")
            .arg(data.join("smoothie-bench.toml"))
            .env_remove("SMOOTHIE_BENCH__BOARDS__EMULATION")
            .arg("--simulator-binary")
            .arg(&sim)
            .arg("--firmware")
            .arg(firmware())
            .args(["--simulate", "mill_3axis_300", "--board", "--board-port-base", &base.to_string()])
            // The log is read back below (ingest packet counts) and kept in the data folder when the test fails.
            .stdout(Stdio::inherit())
            .stderr(std::fs::File::create(data.join("server.log")).expect("server log"))
            .spawn()
            .expect("smoothie-bench starts"),
    );
    let running = |mode: &str| {
        board_status(api).is_some_and(|s| s["state"] == "running" && s["emulation"] == mode)
            && http_answers(base)
    };
    wait_for("board0 running on the firmware", Duration::from_secs(90), || running("exact"));
    let settings = get_json(api, "/api/v1/settings").expect("settings");
    assert_eq!(settings["boards"]["emulation"], "exact", "{settings}");

    // Switch to fast: the board restarts in the new mode, the server keeps running.
    let started = Instant::now();
    let patched =
        request(api, "PATCH", "/api/v1/settings", Some(r#"{"boards":{"emulation":"fast"}}"#)).unwrap();
    assert!(patched.starts_with("HTTP/1.1 200 "), "{patched}");
    wait_for("board0 running as a fast board", Duration::from_mins(1), || running("fast"));
    let switch_ms = started.elapsed().as_millis();
    println!("BENCH switch_to_fast_ms={switch_ms}");
    // A fast board boots in about a second of simulated time; 0.3 to 0.8 s of wall time was measured.
    assert!(switch_ms < 5000, "switching to fast took {switch_ms} ms");
    let status = board_status(api).unwrap();
    assert!(status["restarts"].as_u64().unwrap_or(0) <= 1, "{status}");

    let fast_home_ms = home_and_move(api, base, "fast");
    place_stock_under_the_tool(api);
    let fast_contact = probe(base, "fast");
    let fast_idle = idle_packets_per_second(&data.join("server.log"));
    // The firmware sends about 30 per second at rest; a fast board answering every tiny grant sent 25 000.
    assert!(fast_idle < 500.0, "an idle fast board sent {fast_idle:.0} packets per second");

    // And back to the firmware.
    let patched =
        request(api, "PATCH", "/api/v1/settings", Some(r#"{"boards":{"emulation":"exact"}}"#)).unwrap();
    assert!(patched.starts_with("HTTP/1.1 200 "), "{patched}");
    wait_for("board0 back on the firmware", Duration::from_secs(90), || running("exact"));
    let console = ws_console(base + 1, &["version"], Duration::from_secs(20));
    assert!(console.contains("Build version"), "{console}");
    // The same homing and moves on the firmware end at the same place (from wherever the fast board left the
    // machine: the restart keeps the mechanical pose).
    let exact_home_ms = home_and_move(api, base, "exact");
    // Measured 2.9 s fast against 8.3-9.5 s exact; waiting on each homing lockstep window once made it 8.7 s.
    assert!(fast_home_ms < exact_home_ms, "fast home and move {fast_home_ms} ms, exact {exact_home_ms} ms");
    let exact_contact = probe(base, "exact");
    let exact_idle = idle_packets_per_second(&data.join("server.log"));
    println!("BENCH idle_packets_per_s fast={fast_idle:.0} exact={exact_idle:.0}");
    assert!(
        (fast_contact - exact_contact).abs() < 0.02,
        "probe Z: fast {fast_contact} exact {exact_contact}"
    );
    drop(server);
    // `FAST_MODE_KEEP_LOG=<file>` keeps the server's log for timing analysis.
    if let Some(keep) = std::env::var_os("FAST_MODE_KEEP_LOG") {
        let _ = std::fs::copy(data.join("server.log"), keep);
    }
    let _ = std::fs::remove_dir_all(&data);
}
