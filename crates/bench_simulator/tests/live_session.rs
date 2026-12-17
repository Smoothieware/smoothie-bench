//! Plan 03 step 3.14 item 2 with the real firmware: the main-process route of a live session (`bench_server::runtime`,
//! as `smoothie-bench --simulate mill_3axis_300 --board` runs it) creates board0 on an empty card (the generator
//! writes `config.ini`), starts the firmware, hands its record channel to the real simulator process, and a
//! client talking to the board's own WebSocket port homes the machine and runs a square. Homing completes only
//! because the simulator drives the endstop inputs; the final position is checked against the start and the
//! firmware's full state. Also prints the memory baseline (plan item 4). Ignored by default (needs the real
//! firmware); run with `--ignored --nocapture`.
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request};
use bench_boards::harness::{http_answers, port_owner, ws_console};
use bench_config::board_api::BoardState;
use bench_config::{BoardDefinition, SdBacking};
use bench_server::http::{router, Shared};
use bench_server::http::{ApiConfig, AppState};
use bench_server::live_board::{board_definition, fleet_root, prepare_card};
use bench_server::runtime::{RuntimeOptions, StartContext, StartError};
use bench_types::snapshot::Snapshot;
use bench_types::NullLogger;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

fn firmware() -> PathBuf {
    std::env::var_os("BENCH_FIRMWARE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../out/firmware/smoothie-bench-firmware"),
        PathBuf::from,
    )
}

fn free_base() -> u16 {
    let mut seed = u64::from(std::process::id()) ^ 0x11fe_5e55;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + u16::try_from((seed >> 33) % 30_000).unwrap_or(0);
        if (0..2).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

/// `VmRSS` and `VmHWM` of `pid` in KiB.
fn memory(pid: u32) -> (u64, u64) {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

fn axes(s: &Snapshot) -> Vec<(String, f64, bool)> {
    s.machine
        .as_ref()
        .map_or_else(Vec::new, |m| m.axes.iter().map(|a| (a.axis_id.clone(), a.position, a.homed)).collect())
}

#[test]
#[ignore = "needs the real firmware"]
#[allow(clippy::too_many_lines)]
fn live_board_homes_and_runs_a_square_through_its_own_port() {
    let data = std::env::temp_dir().join(format!("sb-live-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    let template = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bench_config/templates/mill_3axis_300/machine.toml");
    std::fs::copy(&template, data.join("machines/mill_3axis_300.toml")).unwrap();
    let base = free_base();
    let config = ApiConfig { data_dir: data.clone(), ..ApiConfig::default() };
    let state = AppState::new(config, Arc::new(NullLogger));
    state.runtime.configure(RuntimeOptions {
        firmware: firmware(),
        simulator: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim")),
        // Exact boards only here; the fast board would sit next to the simulator.
        fastboard: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim"))
            .with_file_name("smoothie-bench-fastboard"),
        simulator_args: Vec::new(),
        is_unpinned_allowed: false,
    });
    let board = board_definition("mill_3axis_300", base);
    let machine = state.library.read("mill_3axis_300").expect("machine").definition;
    prepare_card(&fleet_root(&data), &machine, &board).expect("card");
    let context = StartContext {
        boards: &state.boards,
        library: &state.library,
        registry: &state.sessions,
        api_port: None,
    };
    state.runtime.start(&context, &board).unwrap_or_else(|e| panic!("board start: {e}"));
    let handle = state.sessions.list().pop().expect("a live session");
    let card = data.join("fleet/board0/sd");
    assert!(card.join("config.ini").is_file(), "the empty card got the generated config.ini");
    assert!(data.join("fleet/board0/board.toml").is_file(), "board.toml written");
    let (ws, board_pid) = (base + 1, state.runtime.status(&board.board_id).pid.expect("firmware pid"));
    let latest = || handle.latest();
    let boot = Instant::now() + Duration::from_secs(90);
    while !http_answers(base) {
        assert!(
            Instant::now() < boot,
            "board never answered HTTP on {base}; snapshot {:?}",
            latest().map(|s| s.session.clone())
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("SESSION after boot {:?}", latest().map(|s| (s.session.clone(), axes(&s))));

    // Homing ($H: grbl_mode is on for mills) completes only if the simulator drives the endstops.
    let mut console = ws_console(ws, &["$H"], Duration::from_secs(5));
    let end = Instant::now() + Duration::from_mins(4);
    let homed = |s: &Option<Arc<Snapshot>>| {
        s.as_ref().is_some_and(|s| !axes(s).is_empty() && axes(s).iter().all(|a| a.2))
    };
    while Instant::now() < end && !homed(&latest()) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let after_home = latest().expect("snapshot");
    console.push_str(&ws_console(ws, &["M119"], Duration::from_secs(3)));
    println!("HOMED {:?} overrides={} console={console:?}", axes(&after_home), after_home.counters.overrides);
    assert!(
        homed(&Some(Arc::clone(&after_home))),
        "every axis homed: {:?}; console {console:?}",
        axes(&after_home)
    );
    assert!(after_home.counters.overrides > 0, "the simulator wrote endstop overrides");
    // Wait for the homing moves (approach, retract, slow approach) to settle.
    let mut settled = axes(&after_home);
    let quiet = Instant::now() + Duration::from_secs(30);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = axes(&latest().expect("snapshot"));
        if now == settled || Instant::now() > quiet {
            break;
        }
        settled = now;
    }
    let home: Vec<f64> = settled.iter().map(|a| a.1).collect();
    let after_settle = latest().expect("snapshot");
    let travel: Vec<_> = after_settle
        .warnings
        .iter()
        .filter(|w| w.code == "machine.out_of_travel")
        .map(|w| w.message.clone())
        .collect();
    assert!(travel.is_empty(), "a normal $H leaves no out-of-travel warning: {travel:?}");

    // A 10 mm square relative to the homed position, through the board's own WebSocket port.
    // The console runs on its own thread: `ws_console` returns only after the last answer, by which time the
    // square is over, so the extents are sampled meanwhile.
    let sender = std::thread::spawn(move || {
        ws_console(
            ws,
            &["G91", "G1 X10 F1200", "G1 Y10 F1200", "G1 X-10 F1200", "G1 Y-10 F1200", "G90", "M400"],
            Duration::from_secs(3),
        )
    });
    let (mut max_x, mut max_y) = (home[0], home[1]);
    let end = Instant::now() + Duration::from_mins(2);
    let mut stable_since: Option<Instant> = None;
    let mut last = Vec::new();
    while Instant::now() < end {
        let s = latest().expect("snapshot");
        let now: Vec<f64> = axes(&s).iter().map(|a| a.1).collect();
        max_x = max_x.max(now[0]);
        max_y = max_y.max(now[1]);
        if now == last && max_x > home[0] + 5.0 {
            if stable_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
                break;
            }
        } else {
            stable_since = None;
        }
        last = now;
        std::thread::sleep(Duration::from_millis(50));
    }
    let square = sender.join().unwrap_or_default();
    let done = latest().expect("snapshot");
    let check = done.machine.as_ref().and_then(|m| m.last_check.clone());
    println!(
        "SQUARE home={home:?} final={:?} max_x={max_x} max_y={max_y} check={check:?} counters={:?} warnings={:?} console={square:?}",
        axes(&done),
        done.counters,
        done.warnings.iter().map(|w| w.code.clone()).collect::<Vec<_>>()
    );
    let (sim_rss, sim_hwm) = handle.pid.map_or((0, 0), memory);
    let (fw_rss, fw_hwm) = memory(board_pid);
    let (main_rss, main_hwm) = memory(std::process::id());
    println!(
        "MEMORY simulator_rss_kib={sim_rss} simulator_hwm_kib={sim_hwm} firmware_rss_kib={fw_rss} firmware_hwm_kib={fw_hwm} test_process_rss_kib={main_rss} test_process_hwm_kib={main_hwm}"
    );
    state.runtime.shutdown();
    let _ = std::fs::remove_dir_all(&data);
    let step = 1.0 / 400.0;
    let final_positions: Vec<f64> = axes(&done).iter().map(|a| a.1).collect();
    for axis in 0..3 {
        assert!(
            (final_positions[axis] - home[axis]).abs() <= step + 1e-9,
            "axis {axis} back at its homed position: {final_positions:?} vs {home:?}"
        );
    }
    assert!((max_x - home[0] - 10.0).abs() <= 0.5, "X travelled about 10 mm: {max_x} from {}", home[0]);
    assert!((max_y - home[1] - 10.0).abs() <= 0.5, "Y travelled about 10 mm: {max_y} from {}", home[1]);
    assert!(check.is_some_and(|c| c.positions_match), "the firmware's full state matches the model");
    assert!(done.counters.dropped == 0, "no records dropped");
}

/// Calls the API in process.
fn api(state: &Shared, method: Method, uri: &str, body: Option<&Value>) -> Value {
    let mut request = Request::builder().method(method).uri(format!("/api/v1{uri}"));
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let body = body.map_or_else(Body::empty, |v| Body::from(v.to_string()));
    let request = request.body(body).expect("request");
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    runtime.block_on(async {
        let response = router(Arc::clone(state)).oneshot(request).await.expect("response");
        assert!(response.status().is_success(), "{uri}: {}", response.status());
        let bytes = to_bytes(response.into_body(), 1 << 24).await.expect("body");
        serde_json::from_slice(&bytes).expect("json")
    })
}

/// `(config is loaded, CFG_W013 is raised, a restart is pending)` of `board0`.
fn restart_view(state: &Shared) -> (bool, bool, bool) {
    let config = api(state, Method::GET, "/boards/board0/config", None);
    let report = api(state, Method::GET, "/boards/board0/compatibility", None);
    let is_loaded = config["is_loaded_by_firmware"].as_bool().expect("flag");
    let is_raised = report["findings"].as_array().expect("findings").iter().any(|f| f["code"] == "CFG_W013");
    let is_pending = report["boards"][0]["restart_pending"].as_bool().expect("flag");
    (is_loaded, is_raised, is_pending)
}

/// Saves a changed `config.ini` under a running board.
fn edit_running_config(state: &Shared) {
    assert_eq!(restart_view(state), (true, false, false));
    let config = api(state, Method::GET, "/boards/board0/config", None);
    let text = format!("{}# edited while running\n", config["text"].as_str().expect("text"));
    let body = serde_json::json!({ "text": text, "base_etag": config["etag"] });
    let saved = api(state, Method::PUT, "/boards/board0/config", Some(&body));
    assert_eq!(saved["is_restart_required"], true);
    assert_eq!(restart_view(state), (false, true, true));
}

#[test]
#[ignore = "needs the real firmware"]
fn a_stopped_board_starts_again_in_the_same_session() {
    let data = std::env::temp_dir().join(format!("sb-live-lifecycle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    let template = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bench_config/templates/mill_3axis_300/machine.toml");
    std::fs::copy(&template, data.join("machines/mill_3axis_300.toml")).unwrap();
    let base = free_base() + 100;
    let state =
        AppState::new(ApiConfig { data_dir: data.clone(), ..ApiConfig::default() }, Arc::new(NullLogger));
    state.runtime.configure(RuntimeOptions {
        firmware: firmware(),
        simulator: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim")),
        // Exact boards only here; the fast board would sit next to the simulator.
        fastboard: PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim"))
            .with_file_name("smoothie-bench-fastboard"),
        simulator_args: Vec::new(),
        is_unpinned_allowed: false,
    });
    let board = board_definition("mill_3axis_300", base);
    let machine = state.library.read("mill_3axis_300").expect("machine").definition;
    prepare_card(&fleet_root(&data), &machine, &board).expect("card");
    // An image-backed card: the firmware reads a working folder filled from the image.
    state.boards.write(&board).expect("stored");
    bench_boards::card_images::create(&state.boards.folder(&board.board_id), 64).expect("image");
    let board = BoardDefinition { sd: SdBacking::Image { size_mib: 64 }, ..board };
    state.boards.write(&board).expect("stored");
    let context = StartContext {
        boards: &state.boards,
        library: &state.library,
        registry: &state.sessions,
        api_port: None,
    };
    let answers = |what: &str| {
        let end = Instant::now() + Duration::from_secs(90);
        while !http_answers(base) {
            assert!(Instant::now() < end, "board never answered after the {what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let mut pids = Vec::new();
    for round in ["first start", "second start", "restart"] {
        if round == "restart" {
            state.runtime.restart(&context, &board).expect(round);
            assert_eq!(state.runtime.status(&board.board_id).state, Some(BoardState::Restarting));
        } else {
            state.runtime.start(&context, &board).unwrap_or_else(|e| panic!("{round}: {e}"));
        }
        answers(round);
        // Motion needs time granted by the simulator: the board is attached and read.
        let console = ws_console(base + 1, &["G91", "G1 X1 F600", "M400"], Duration::from_secs(20));
        let deadline = std::time::Instant::now() + std::time::Duration::from_mins(1);
        let mut status = state.runtime.status(&board.board_id);
        while matches!(status.state, Some(BoardState::Starting | BoardState::Restarting))
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
            status = state.runtime.status(&board.board_id);
        }
        assert_eq!(status.state, Some(BoardState::Running), "{round}");
        let booted = state.runtime.booted_hashes(&board.board_id).expect("hashes of a running board");
        assert!(booted.config.is_some(), "{round}: the firmware booted with a config.ini");
        assert!(console.contains("ok"), "{round}: {console:?}");
        assert!(!status.log.is_empty(), "{round}: console lines are kept");
        pids.push(status.pid.expect("pid"));
        if round == "second start" {
            edit_running_config(&state);
        }
        if round == "restart" {
            assert_eq!(restart_view(&state), (true, false, false), "the restarted firmware read the edit");
        }
        if round == "first start" {
            let again = state.runtime.start(&context, &board);
            assert!(matches!(again, Err(StartError::State { .. })), "{again:?}");
            state.runtime.stop(&board.board_id).expect("stop");
            assert!(!http_answers(base), "a stopped board does not answer");
            assert!(state.runtime.status(&board.board_id).state.is_none());
        }
    }
    assert!(pids[0] != pids[1] && pids[1] != pids[2], "{pids:?}");
    assert_eq!(state.sessions.list().len(), 1, "one session per machine");
    state.runtime.shutdown();
    let folder = state.boards.folder(&board.board_id);
    assert!(!bench_boards::card_images::is_open(&folder), "the final write-back marked the card synced");
    let _ = std::fs::remove_dir_all(&data);
}
