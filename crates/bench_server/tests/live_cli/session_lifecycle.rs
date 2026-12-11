//! API lifecycle checks against a pinned firmware process and its supervisor.
use super::*;
use serde_json::{json, Value};
#[path = "session_lifecycle/part.rs"]
mod part;

const SESSION: &str = "/api/v1/sessions/live_mill_3axis_300";
const STATE: &str = "/api/v1/sessions/live_mill_3axis_300/state";
const RELOAD: &str = "/api/v1/sessions/live_mill_3axis_300/reload_definition";
const PLAYBACK: &str = "/api/v1/sessions/live_mill_3axis_300/playback";
const STOCK: &str = "/api/v1/sessions/live_mill_3axis_300/workpieces";
const DEFINITION: &str = "/api/v1/machines/mill_3axis_300";
const BOARD: &str = "/api/v1/boards/board0";
const SIMULATOR: &str = "/api/v1/processes/sim_mill_3axis_300";
const CREATE_SESSION: &str = r#"{"kind":"live","machine_id":"mill_3axis_300"}"#;

struct Data(PathBuf);

impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[allow(clippy::needless_pass_by_value)] // the helper consumes its fixture
fn checked_response(response: String, status: u16) -> Value {
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with(&format!("HTTP/1.1 {status} ")), "{response}");
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).unwrap()
    }
}

fn call(api: u16, method: &str, route: &str, body: Option<&str>, status: u16) -> Value {
    checked_response(
        request_with_deadline(api, route, method, body, Duration::from_secs(30)).unwrap(),
        status,
    )
}

fn rename_machine(api: u16, name: &str) -> u64 {
    let get = request(api, DEFINITION, None).unwrap();
    let etag = get.lines().find_map(|line| line.strip_prefix("etag: ")).unwrap();
    let patch = json!({"name": name}).to_string();
    let changed = request_with_headers(
        api,
        DEFINITION,
        "PATCH",
        Some(&patch),
        Duration::from_secs(12),
        &[("If-Match", etag)],
    )
    .unwrap();
    let revision = changed
        .lines()
        .find_map(|line| line.strip_prefix("etag: \"rev-")?.strip_suffix('"'))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(checked_response(changed, 200)["name"], name);
    revision
}

fn cut_stock(api: u16, firmware_websocket: u16) -> Value {
    let state = get_json(api, STATE).unwrap();
    let tip = &state["machine"]["tool"]["tip_mm"];
    let x = tip[0].as_f64().unwrap();
    let y = tip[1].as_f64().unwrap() - state["machine"]["axes"][1]["position"].as_f64().unwrap();
    let z = tip[2].as_f64().unwrap() + 100.0;
    let create = json!({
        "id": "lifecycle_stock", "name": "Session lifecycle stock",
        "shape": {"kind": "box", "size_mm": [12.0, 12.0, 5.0]},
        "origin_in_machine_mm": [x - 3.0, y - 6.0, z - 5.2],
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "full",
    });
    let stock = call(api, "POST", STOCK, Some(&create.to_string()), 201);
    let program = ["G21", "G91", "M3 S100", "G4 S3", "G1 Z-0.8 F300", "G1 X4 F600", "G0 Z0.8", "M5", "M400"];
    let response = ws_console(firmware_websocket, &program, Duration::from_secs(90));
    assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
    let mut cut = Value::Null;
    wait_for("the milled stock checksum", Duration::from_secs(15), || {
        cut = get_json(api, STATE).unwrap()["workpiece"].clone();
        cut["removed_mm3"].as_f64().is_some_and(|removed| removed > 1.0)
            && cut["checksum"] != stock["checksum"]
            && cut["checksum"] != "0000000000000000"
    });
    cut
}

fn wait_for_stock(api: u16, expected: &Value) {
    wait_for("the retained edited stock", Duration::from_secs(15), || {
        get_json(api, STATE).is_some_and(|snapshot| snapshot["workpiece"]["checksum"] == expected["checksum"])
    });
    let stock = &get_json(api, STATE).unwrap()["workpiece"];
    for field in ["id", "checksum", "volume_mm3", "removed_mm3"] {
        assert_eq!(stock[field], expected[field], "retained stock {field}");
    }
}

#[test]
#[ignore = "needs the real firmware"]
fn live_session_preserves_cut_stock_and_stops_firmware_on_delete() {
    let data = Data(std::env::temp_dir().join(format!("sb-live-session-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    fs::write(
        machines.join("mill_3axis_300.toml"),
        include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x06a2), free_ports(2, 0x06b4));
    let server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    let running = get_json(api, SESSION).unwrap();
    let settled_stock = cut_stock(api, base + 1);
    let running_revision = running["machine_revision"].as_u64().unwrap();

    let held_revision = rename_machine(api, "Held revision");
    assert!(held_revision > running_revision);
    let refused = call(api, "POST", RELOAD, None, 409);
    assert_eq!(refused["code"], "session_state_conflict");
    assert_eq!(refused["details"]["allowed"], json!(["waiting_for_board", "held"]));
    assert_eq!(get_json(api, SESSION).unwrap()["machine_revision"], running_revision);
    let refused = call(api, "DELETE", &format!("{SESSION}?discard_journal=true"), None, 409);
    assert_eq!(refused["code"], "boards_running");
    assert_eq!(refused["details"]["board_ids"], json!(["board0"]));
    wait_for_stock(api, &settled_stock);

    call(api, "POST", PLAYBACK, Some(r#"{"is_paused":true}"#), 200);
    wait_for("the held live session", Duration::from_secs(10), || {
        get_json(api, SESSION).is_some_and(|session| session["state"] == "held")
    });
    call(api, "POST", RELOAD, None, 202);
    wait_for("the accepted held definition revision", Duration::from_secs(10), || {
        get_json(api, SESSION).is_some_and(|session| session["machine_revision"] == held_revision)
    });
    wait_for_stock(api, &settled_stock);

    let next_revision = rename_machine(api, "Next live session revision");
    assert!(next_revision > held_revision);
    let refused = call(api, "DELETE", SESSION, None, 409);
    assert_eq!(refused["code"], "boards_running");
    assert_eq!(refused["details"]["board_ids"], json!(["board0"]));
    assert!(http_answers(base));
    let firmware_pid = get_json(api, "/api/v1/processes/fw_board0").unwrap()["pid"].as_u64().unwrap();
    let simulator_pid = running["simulator"]["pid"].as_u64().unwrap();
    wait_for_stock(api, &settled_stock);

    call(api, "DELETE", &format!("{SESSION}?stop_boards=true"), None, 204);
    call(api, "GET", SESSION, None, 404);
    let board = get_json(api, BOARD).unwrap();
    assert_eq!(board["status"]["state"], "stopped");
    assert_eq!(board["status"]["last_exit"], "stopped");
    assert!(board["status"]["pid"].is_null());
    for pid in [firmware_pid, simulator_pid] {
        assert!(!Path::new(&format!("/proc/{pid}")).exists(), "owned process {pid} survived deletion");
    }
    for port in [base, base + 1] {
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "board port {port} remained open");
    }

    for recreation in 0..2 {
        call(api, "POST", "/api/v1/sessions", Some(CREATE_SESSION), 201);
        wait_for("the newly saved definition on the recreated session", Duration::from_secs(10), || {
            get_json(api, SESSION).is_some_and(|session| session["machine_revision"] == next_revision)
        });
        wait_for_stock(api, &settled_stock);
        if recreation == 0 {
            let old = get_json(api, SIMULATOR).unwrap()["pid"].as_u64().unwrap();
            signal_child_of(&server.0, old, libc::SIGKILL);
            wait_for("the supervised simulator replacement", Duration::from_secs(30), || {
                get_json(api, SIMULATOR)
                    .and_then(|process| process["pid"].as_u64())
                    .is_some_and(|pid| pid != old)
            });
            wait_for("the recovered definition", Duration::from_secs(10), || {
                get_json(api, SESSION).is_some_and(|session| session["machine_revision"] == next_revision)
            });
            wait_for_stock(api, &settled_stock);
        }
        call(api, "DELETE", SESSION, None, 204);
    }
    call(api, "POST", "/api/v1/sessions", Some(CREATE_SESSION), 201);
    call(api, "DELETE", &format!("{SESSION}?discard_journal=true"), None, 204);
    call(api, "POST", "/api/v1/sessions", Some(CREATE_SESSION), 201);
    wait_for("the stock-free session after explicit discard", Duration::from_secs(10), || {
        get_json(api, STATE).is_some_and(|snapshot| snapshot["workpiece"].is_null())
    });
    println!("Live deletion stopped both processes; cut stock checksum {}, removed {} mm³, through revisions {running_revision}, {held_revision}, and {next_revision}, recreation and supervised crash recovery",
        settled_stock["checksum"], settled_stock["removed_mm3"]);
    drop(server);
}

/// The firmware's laser output burns the stock through the machine model and the laser process.
#[test]
#[ignore = "needs the real firmware"]
fn live_laser_burns_wood_stock() {
    const SESSION: &str = "/api/v1/sessions/live_laser_corexy_400";
    const STATE: &str = "/api/v1/sessions/live_laser_corexy_400/state";
    const STOCK: &str = "/api/v1/sessions/live_laser_corexy_400/workpieces";
    let data = Data(std::env::temp_dir().join(format!("sb-live-laser-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    fs::write(
        machines.join("laser_corexy_400.toml"),
        include_str!("../../../bench_config/templates/laser_corexy_400/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x07c2), free_ports(2, 0x07d4));
    let _server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "laser_corexy_400".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    let state = get_json(api, STATE).unwrap();
    let tip = &state["machine"]["tool"]["tip_mm"];
    let (x, y, z) = (tip[0].as_f64().unwrap(), tip[1].as_f64().unwrap(), tip[2].as_f64().unwrap());
    let create = json!({
        "id": "laser_stock", "name": "Laser stock",
        "shape": {"kind": "box", "size_mm": [12.0, 6.0, 3.0]},
        // The top face sits at the template's 20 mm focus distance; the part frame rides on the Z bed.
        "origin_in_machine_mm": [x - 3.0, y - 3.0, z + state["machine"]["axes"][2]["position"].as_f64().unwrap() - 23.0],
        "material": "plywood", "pitch_mm": 0.1, "resolution_mode": "full",
    });
    let stock = call(api, "POST", STOCK, Some(&create.to_string()), 201);
    let response = ws_console(base + 1, &["G21", "G91", "G1 X5 F600 S1", "M400"], Duration::from_secs(90));
    assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
    wait_for("the burnt stock", Duration::from_secs(15), || {
        let burnt = &get_json(api, STATE).unwrap()["workpiece"];
        burnt["removed_mm3"].as_f64().is_some_and(|removed| removed > 0.05)
            && burnt["checksum"] != stock["checksum"]
    });
}

/// The firmware's moves draw on a sheet with the plotter template's pen, and the drawing is downloadable.
#[test]
#[ignore = "needs the real firmware"]
fn live_plotter_draws_on_a_sheet() {
    const SESSION: &str = "/api/v1/sessions/live_plotter_corexy_400";
    const STATE: &str = "/api/v1/sessions/live_plotter_corexy_400/state";
    const STOCK: &str = "/api/v1/sessions/live_plotter_corexy_400/workpieces";
    let data = Data(std::env::temp_dir().join(format!("sb-live-plotter-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    fs::write(
        machines.join("plotter_corexy_400.toml"),
        include_str!("../../../bench_config/templates/plotter_corexy_400/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x08e2), free_ports(2, 0x08f4));
    let _server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "plotter_corexy_400".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    let state = get_json(api, STATE).unwrap();
    let tip = &state["machine"]["tool"]["tip_mm"];
    let (x, y, z) = (tip[0].as_f64().unwrap(), tip[1].as_f64().unwrap(), tip[2].as_f64().unwrap());
    // The sheet's top face is 2 mm below the pen tip. Positive Z lowers the bed, so Z-2 raises it to the pen.
    let create = json!({
        "id": "sheet", "name": "Sheet",
        "shape": {"kind": "box", "size_mm": [30.0, 30.0, 1.0]},
        // The part frame rides on the bed, whose Z joint adds to the tip height.
        "origin_in_machine_mm": [x - 10.0, y - 10.0, z + state["machine"]["axes"][2]["position"].as_f64().unwrap() - 3.0],
        "material": "plywood", "pitch_mm": 0.5, "resolution_mode": "full",
    });
    call(api, "POST", STOCK, Some(&create.to_string()), 201);
    let program = ["G21", "G91", "G1 Z-2 F300", "G1 X5 F600", "G1 Y5 F600", "G1 Z2 F300", "M400"];
    let response = ws_console(base + 1, &program, Duration::from_secs(90));
    assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
    let strokes = format!("{STOCK}/sheet/layers/plotter");
    wait_for("the drawn L", Duration::from_secs(15), || {
        get_json(api, &strokes).is_some_and(|sheet| {
            sheet["strokes"].as_array().is_some_and(|strokes| {
                strokes.len() == 1 && strokes[0]["points"].as_array().is_some_and(|points| points.len() >= 3)
            })
        })
    });
}

/// The firmware moves the SCARA nozzle to the tray, picks a part with the vacuum switch and places it.
#[test]
#[ignore = "needs the real firmware"]
fn live_pick_and_place_moves_a_part() {
    const SESSION: &str = "/api/v1/sessions/live_pick_place_scara";
    const STATE: &str = "/api/v1/sessions/live_pick_place_scara/state";
    let data = Data(std::env::temp_dir().join(format!("sb-live-pnp-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    fs::write(
        machines.join("pick_place_scara.toml"),
        include_str!("../../../bench_config/templates/pick_place_scara/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x09a2), free_ports(2, 0x09b4));
    let _server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "pick_place_scara".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    let tip = get_json(api, STATE).unwrap()["machine"]["tool"]["tip_mm"].clone();
    let at = |i: usize| tip[i].as_f64().unwrap();
    // Above the tray pick position (40, 30, -45), then straight down.
    let travel = format!("G0 X{:.3} Y{:.3}", 40.0 - at(0), 30.0 - at(1));
    let down = format!("G1 Z{:.3} F3000", -45.0 - at(2));
    let program = [
        "G21",
        "G91",
        &travel,
        &down,
        "M400",
        "M10",
        "G4 P200",
        "G1 Z10 F3000",
        "G0 X20",
        "G1 Z-10 F3000",
        "M400",
        "M11",
        "G4 P200",
        "G1 Z10 F3000",
        "M400",
    ];
    let response = ws_console(base + 1, &program, Duration::from_mins(2));
    assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
    let mut machine = serde_json::Value::Null;
    let placed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wait_for("the placed part", Duration::from_secs(15), || {
            machine = get_json(api, STATE).unwrap()["machine"].clone();
            machine["parts"]["placed_total"] == 1
        });
    }));
    assert!(placed.is_ok(), "{} {} {}", tip, machine["tool"], machine["parts"]);
    assert_eq!(machine["parts"]["feeders"][0]["remaining"], 19);
}

/// `M6 T<n>` sent to the real firmware changes the tool held by the machine model.
#[test]
#[ignore = "needs the real firmware"]
fn live_tool_change_follows_m6() {
    const SESSION: &str = "/api/v1/sessions/live_atc_mill";
    const STATE: &str = "/api/v1/sessions/live_atc_mill/state";
    let data = Data(std::env::temp_dir().join(format!("sb-live-atc-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    let template = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml")
        .replace("mill_3axis_300", "atc_mill");
    let changer = "\n[[peripherals]]\ntype = \"tool_changer\"\nperipheral_id = \"atc\"\nkind = \"rack_linear\"\nspindle = \"spindle\"\nslots = [{ slot_id = \"1\", position_mm = [0.0, 0.0, 0.0], tool_id = \"endmill_3mm_2f\", occupied = true }]\n";
    fs::write(machines.join("atc_mill.toml"), template + changer).unwrap();
    let (api, base) = (free_ports(1, 0x0a12), free_ports(2, 0x0a24));
    let _server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "atc_mill".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    for (line, expected) in [("M6 T0", serde_json::Value::Null), ("M6 T1", "endmill_3mm_2f".into())] {
        let response = ws_console(base + 1, &[line, "G4 P100", "M400"], Duration::from_mins(1));
        assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
        let mut tool = serde_json::Value::Null;
        let seen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            wait_for("the tool change", Duration::from_secs(15), || {
                tool = get_json(api, STATE).unwrap()["machine"]["tool"].clone();
                tool["active_tool"] == expected
            });
        }));
        assert!(seen.is_ok(), "{line}: {response:?} {tool}");
    }
}

#[test]
#[ignore = "requires BENCH_FIRMWARE"]
fn live_drawbar_cycle_moves_the_tool() {
    const SESSION: &str = "/api/v1/sessions/live_atc_drawbar";
    const STATE: &str = "/api/v1/sessions/live_atc_drawbar/state";
    let data = Data(std::env::temp_dir().join(format!("sb-live-drawbar-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    let template = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml")
        .replace("mill_3axis_300", "atc_drawbar");
    let run = |position: [f64; 3], salt: u64| {
        let changer = format!(
            "\n[[peripherals]]\ntype = \"tool_changer\"\nperipheral_id = \"atc\"\nkind = \"rack_linear\"\nspindle = \"spindle\"\ndrawbar_pin = \"PG6\"\nsequence_hint = \"drawbar_cycle\"\nslots = [{{ slot_id = \"1\", position_mm = {position:?}, tool_id = \"endmill_6mm_2f\", occupied = true }}]\n"
        );
        fs::write(machines.join("atc_drawbar.toml"), template.clone() + &changer).unwrap();
        let (api, base) = (free_ports(1, 0x0b12 + salt), free_ports(2, 0x0b24 + salt));
        let server = start(
            &data.0,
            api,
            &[
                "--simulate".into(),
                "atc_drawbar".into(),
                "--board".into(),
                "--board-port-base".into(),
                base.to_string(),
            ],
        );
        wait_for("the live session and firmware", Duration::from_secs(90), || {
            http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
        });
        (server, api, base)
    };
    let tip = {
        let (_server, api, _) = run([0.0; 3], 0);
        get_json(api, STATE).unwrap()["machine"]["tool"]["tip_mm"].clone()
    };
    let position = [tip[0].as_f64().unwrap(), tip[1].as_f64().unwrap(), 0.0];
    let (_server, api, base) = run(position, 64);
    let endmill = serde_json::Value::from("endmill_6mm_2f");
    // Release into the slot, clamp away from it, then come back and pick the tool up again.
    let steps: [(&[&str], serde_json::Value); 4] = [
        (&["M64"], serde_json::Value::Null),
        (&["G91", "G0 X40 F3000", "M400", "M65"], serde_json::Value::Null),
        (&["M64", "G91", "G0 X-40 F3000", "M400"], serde_json::Value::Null),
        (&["M65"], endmill),
    ];
    for (lines, expected) in steps {
        let mut sent = lines.to_vec();
        sent.extend(["G4 P100", "M400"]);
        let response = ws_console(base + 1, &sent, Duration::from_secs(90));
        assert!(response.contains("ok") && !response.contains("error"), "{lines:?}: {response:?}");
        let mut tool = serde_json::Value::Null;
        let seen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            wait_for("the tool to move", Duration::from_secs(15), || {
                tool = get_json(api, STATE).unwrap()["machine"]["tool"].clone();
                tool["active_tool"] == expected
            });
        }));
        assert!(seen.is_ok(), "{lines:?} at {position:?}: {response:?} {tool}");
    }
    // The firmware moved and declared every input pin of the template.
    let state = get_json(api, STATE).unwrap();
    assert!(!state.to_string().contains("INPUT_PIN_NOT_READ"), "{}", state["warnings"]);
}

#[test]
#[ignore = "needs the real firmware"]
fn live_servo_plotter_lifts_the_pen_with_m280() {
    const SESSION: &str = "/api/v1/sessions/live_plotter_a3";
    const STATE: &str = "/api/v1/sessions/live_plotter_a3/state";
    const STOCK: &str = "/api/v1/sessions/live_plotter_a3/workpieces";
    let data = Data(std::env::temp_dir().join(format!("sb-live-a3-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    fs::write(
        machines.join("plotter_a3.toml"),
        include_str!("../../../bench_config/templates/plotter_a3/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x0c12), free_ports(2, 0x0c24));
    let _server = start(
        &data.0,
        api,
        &[
            "--simulate".into(),
            "plotter_a3".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the live session and firmware", Duration::from_secs(90), || {
        http_answers(base) && get_json(api, SESSION).is_some_and(|session| session["state"] == "running")
    });
    let tip = get_json(api, STATE).unwrap()["machine"]["tool"]["tip_mm"].clone();
    let at = |i: usize| tip[i].as_f64().unwrap();
    let create = json!({
        "id": "sheet", "name": "Sheet",
        "shape": {"kind": "box", "size_mm": [60.0, 60.0, 1.0]},
        "origin_in_machine_mm": [at(0) - 30.0, at(1) - 30.0, at(2) - 10.0],
        "material": "plywood", "pitch_mm": 0.5, "resolution_mode": "full",
    });
    call(api, "POST", STOCK, Some(&create.to_string()), 201);
    // A travel with the pen up, then an L with it down.
    let program = [
        "G21",
        "G91",
        "M280 S7.5",
        "G4 P200",
        "G0 X3 F3000",
        "M400",
        "M280 S3",
        "G4 P200",
        "G1 X5 F600",
        "G1 Y5 F600",
        "M400",
        "M280 S7.5",
        "G4 P200",
        "G0 X3 F3000",
        "M400",
    ];
    let response = ws_console(base + 1, &program, Duration::from_secs(90));
    assert!(response.contains("ok") && !response.contains("error"), "{response:?}");
    let layer = format!("{STOCK}/sheet/layers/plotter");
    let mut sheet = serde_json::Value::Null;
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wait_for("the drawn L", Duration::from_secs(15), || {
            sheet = get_json(api, &layer).unwrap_or_default();
            sheet["strokes"].as_array().is_some_and(|strokes| {
                strokes.len() == 1 && strokes[0]["points"].as_array().is_some_and(|points| points.len() >= 3)
            })
        });
    }));
    assert!(drawn.is_ok(), "{response:?} {sheet}");
}
