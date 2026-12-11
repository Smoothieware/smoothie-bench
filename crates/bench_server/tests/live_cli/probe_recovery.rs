use super::{
    free_ports, get_json, http_answers, request, signal_child_of, start, wait_for, ws_console, TestServer,
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const SESSION: &str = "/api/v1/sessions/live_mill_3axis_300";
const SIMULATOR: &str = "/api/v1/processes/sim_mill_3axis_300";
const FIRMWARE: &str = "/api/v1/processes/fw_board0";
const PROBE: &str = "G38.2 Z-3 F60";

struct LiveProbe {
    server: Option<TestServer>,
    data: PathBuf,
    api: u16,
    firmware_http: u16,
    initial_z: f64,
    step_mm: f64,
}

impl LiveProbe {
    fn start(label: &str, salt: u64) -> Self {
        let data = std::env::temp_dir().join(format!("sb-probe-{label}-{}", std::process::id()));
        fs::create_dir_all(data.join("machines")).unwrap();
        let template = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml");
        fs::write(data.join("machines/mill_3axis_300.toml"), template).unwrap();
        let api = free_ports(1, salt);
        let firmware_http = free_ports(2, salt + 1);
        let server = start(
            &data,
            api,
            &[
                "--simulate".into(),
                "mill_3axis_300".into(),
                "--board".into(),
                "--board-port-base".into(),
                firmware_http.to_string(),
            ],
        );
        let mut fixture =
            Self { server: Some(server), data, api, firmware_http, initial_z: 0.0, step_mm: 0.0 };
        wait_for("the probe firmware and declared machine", Duration::from_secs(90), || {
            http_answers(firmware_http)
                && fixture.snapshot().is_some_and(|s| s["session"]["state"] == "running")
        });
        let snapshot = fixture.snapshot().unwrap();
        let tool = &snapshot["machine"]["tool"]["tip_mm"];
        let x = tool[0].as_f64().unwrap();
        let table_y = snapshot["machine"]["axes"][1]["position"].as_f64().unwrap();
        let y = tool[1].as_f64().unwrap() - table_y;
        let z = tool[2].as_f64().unwrap();
        fixture.initial_z = z;
        let motors = snapshot["session"]["boards"][0]["declared"]["actuators"].as_array().unwrap();
        let z_motor = motors.iter().find(|motor| motor["actuator"] == 2).unwrap();
        fixture.step_mm = 1.0 / z_motor["steps_per_mm"].as_f64().unwrap();
        let stock = json!({
            "id": "probe_stock", "name": "Recovery probe stock",
            "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
            "origin_in_machine_mm": [x - 4.0, y - 4.0, z + 93.0],
            "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
        });
        fs::write(fixture.data.join("probe-stock.json"), stock.to_string()).unwrap();
        let created = request(api, &format!("{SESSION}/workpieces"), Some(&stock.to_string())).unwrap();
        assert!(created.starts_with("HTTP/1.1 201 "), "{created}");
        fixture
    }

    fn snapshot(&self) -> Option<Value> {
        get_json(self.api, &format!("{SESSION}/state"))
    }

    fn set_recording(&self, action: &str, name: &str) {
        let body = json!({ "action": action, "name": name }).to_string();
        let response = request(self.api, &format!("{SESSION}/recording"), Some(&body)).unwrap();
        assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
    }

    fn verify_recording(&self, name: &str, label: &str, transitions: u64) {
        let bench = std::env::var_os("BENCH_TEST_SERVER")
            .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
        let replay = Command::new(bench.with_file_name("smoothie-bench-sim"))
            .arg("verify-inputs")
            .arg(self.data.join(format!("recordings/{name}.sbrec")))
            .arg("--data-dir")
            .arg(&self.data)
            .arg("--stock")
            .arg(self.data.join("probe-stock.json"))
            .output()
            .unwrap();
        assert!(
            replay.status.success(),
            "{label}: {}\n{}",
            String::from_utf8_lossy(&replay.stdout),
            String::from_utf8_lossy(&replay.stderr)
        );
        let output = String::from_utf8_lossy(&replay.stdout);
        let summary = output
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|message| message["type"] == "summary")
            .expect("replay transition summary");
        assert_eq!(summary["recorded_transitions"], transitions, "{label}: {output}");
        println!("{label}: {output}");
    }

    fn assert_replay_reports_no_return_path(&self, name: &str) {
        let body =
            json!({ "kind": "replay", "recording_id": name, "speed": 1.0, "machine_id": "mill_3axis_300" });
        let created = request(self.api, "/api/v1/sessions", Some(&body.to_string())).unwrap();
        let (_, json_body) = created.split_once("\r\n\r\n").unwrap();
        let session: Value = serde_json::from_str(json_body).unwrap_or_else(|_| panic!("{created}"));
        let id = session["session_id"]
            .as_str()
            .or_else(|| session["id"].as_str())
            .unwrap_or_else(|| panic!("{created}"));
        let stock = fs::read_to_string(self.data.join("probe-stock.json")).unwrap();
        let stocked = request(self.api, &format!("/api/v1/sessions/{id}/workpieces"), Some(&stock)).unwrap();
        assert!(stocked.starts_with("HTTP/1.1 201 "), "{stocked}");
        let played = request(
            self.api,
            &format!("/api/v1/sessions/{id}/playback"),
            Some(r#"{"is_paused":false,"speed":"max"}"#),
        )
        .unwrap();
        assert!(played.starts_with("HTTP/1.1 2"), "{played}");
        wait_for("the replay to report that it has no return channel", Duration::from_mins(2), || {
            get_json(self.api, &format!("/api/v1/sessions/{id}/state"))
                .is_some_and(|s| s.to_string().contains("RETURN_CHANNEL_UNAVAILABLE"))
        });
    }

    fn run_probe(&self, command: &str) -> String {
        ws_console(self.firmware_http + 1, &[command], Duration::from_mins(2))
    }

    fn assert_contact(&self, report: &str, since_index: u64) -> Value {
        let report_z: f64 = report
            .split_once("[PRB:")
            .and_then(|(_, tail)| {
                let (coordinates, tail) = tail.split_once(":1]")?;
                if tail.contains("ALARM") {
                    return None;
                }
                coordinates.split(',').nth(2)?.parse().ok()
            })
            .unwrap_or_else(|| panic!("expected successful firmware contact, received {report:?}"));
        let query = format!("{SESSION}/probe_results?since_index={since_index}");
        let mut contact = None;
        wait_for("firmware to confirm reading the recovery probe contact", Duration::from_secs(10), || {
            contact = get_json(self.api, &query).and_then(|rows| {
                rows["items"]
                    .as_array()?
                    .iter()
                    .find(|row| row["is_contact"] == true && row["timing"]["first_read_at_us"].is_u64())
                    .cloned()
            });
            contact.is_some()
        });
        let contact = contact.unwrap();
        let z = contact["position_mm"][2].as_f64().unwrap();
        let budget = contact["timing"]["error_budget_mm"].as_f64().unwrap();
        assert!((z - (self.initial_z + 98.0)).abs() <= 0.001, "{contact}");
        // Firmware prints only three decimals. The electrical budget excludes step quantization and display rounding.
        assert!((report_z + 1.0).abs() <= self.step_mm + budget + 0.0005, "{report}: {contact}");
        assert!(budget < 0.001, "{contact}");
        contact
    }

    fn retract(&self) {
        let report = ws_console(self.firmware_http + 1, &["G0 Z0"], Duration::from_secs(10));
        assert!(!report.contains("ALARM"), "{report}");
        wait_for("the probe to retract to its original position", Duration::from_secs(15), || {
            self.snapshot()
                .and_then(|s| s["machine"]["tool"]["tip_mm"][2].as_f64())
                .is_some_and(|z| (z - self.initial_z).abs() <= self.step_mm)
        });
    }
}

impl Drop for LiveProbe {
    fn drop(&mut self) {
        drop(self.server.take());
        let _ = fs::remove_dir_all(&self.data);
    }
}

#[test]
#[ignore = "needs the real firmware"]
fn live_probe_cycles_on_each_side_of_a_normal_firmware_restart() {
    let fixture = LiveProbe::start("board-restart", 0xf06);
    let first_board = fixture.snapshot().unwrap()["session"]["boards"][0]["generation"].as_u64().unwrap();
    fixture.set_recording("start", "probe_board_restart");
    let first = fixture.assert_contact(&fixture.run_probe(PROBE), 0);
    fixture.retract();
    let response = request(fixture.api, "/api/v1/boards/board0/restart", Some("{}")).unwrap();
    assert!(response.starts_with("HTTP/1.1 202 "), "{response}");
    wait_for("the normal restart to start a new firmware generation", Duration::from_secs(90), || {
        fixture.snapshot().is_some_and(|s| {
            let board = &s["session"]["boards"][0];
            board["generation"].as_u64().is_some_and(|generation| generation > first_board)
                && board["phase"] == "running"
                && http_answers(fixture.firmware_http)
        })
    });
    let second = fixture.assert_contact(&fixture.run_probe(PROBE), first["index"].as_u64().unwrap() + 1);
    assert_eq!(first["position_mm"], second["position_mm"]);
    fixture.set_recording("stop", "probe_board_restart");
    fixture.verify_recording("probe_board_restart", "Exact probe replay across normal firmware restart", 3);
    fixture.assert_replay_reports_no_return_path("probe_board_restart");
    fixture.retract();
    let state = fixture.snapshot().unwrap().to_string();
    assert!(
        !state.contains("PROBE_NO_CONTACT")
            && !state.contains("INPUT_PIN_NOT_READ")
            && !state.contains("INPUT_OVERRIDE_UNREAD")
            && !state.contains("PROBE_FALSE_TRIGGER")
            && !state.contains("PROBE_ARMED_WHILE_CUTTING"),
        "{state}"
    );
}

#[test]
#[ignore = "needs the real firmware"]
fn live_probe_finishes_when_only_the_simulator_crashes_during_approach() {
    let fixture = LiveProbe::start("sim-restart", 0xf29);
    let simulator = get_json(fixture.api, SIMULATOR).unwrap()["pid"].as_u64().unwrap();
    let firmware = get_json(fixture.api, FIRMWARE).unwrap()["pid"].as_u64().unwrap();
    let board_generation =
        fixture.snapshot().unwrap()["session"]["boards"][0]["generation"].as_u64().unwrap();
    let port = fixture.firmware_http + 1;
    let probing = std::thread::spawn(move || ws_console(port, &[PROBE], Duration::from_mins(2)));
    let mut travel = 0.0;
    wait_for(
        "the firmware probe to approach stock before the simulator crash",
        Duration::from_secs(30),
        || {
            if let Some(z) = fixture.snapshot().and_then(|s| s["machine"]["tool"]["tip_mm"][2].as_f64()) {
                travel = fixture.initial_z - z;
            }
            travel > 0.2
        },
    );
    assert!(travel < 0.75, "probe progressed {travel} mm before SIGKILL");
    signal_child_of(&fixture.server.as_ref().unwrap().0, simulator, libc::SIGKILL);
    let report = probing.join().unwrap();
    let recovered = fixture.assert_contact(&report, 0);
    assert_ne!(get_json(fixture.api, SIMULATOR).unwrap()["pid"], simulator);
    assert_eq!(get_json(fixture.api, FIRMWARE).unwrap()["pid"], firmware);
    assert_eq!(fixture.snapshot().unwrap()["session"]["boards"][0]["generation"], board_generation);
    println!("Continued an approach after simulator SIGKILL at {travel:.4} mm: {report:?}");
    fixture.retract();
    fixture.set_recording("start", "probe_after_sim_restart");
    // Keep the 1 mm capture short even when the host advances slowly through 50 µs grants.
    let next = fixture
        .assert_contact(&fixture.run_probe("G38.2 Z-3 F300"), recovered["index"].as_u64().unwrap() + 1);
    assert_eq!(next["position_mm"], recovered["position_mm"]);
    fixture.set_recording("stop", "probe_after_sim_restart");
    fixture.verify_recording(
        "probe_after_sim_restart",
        "Exact replay of the next cycle on recovered firmware",
        1,
    );
}

#[test]
#[ignore = "needs the real firmware"]
fn live_probe_with_the_spindle_turning_is_reported() {
    let fixture = LiveProbe::start("spinning", 0xf51);
    let report = ws_console(fixture.firmware_http + 1, &["M3 S12000", "M400"], Duration::from_mins(1));
    assert!(!report.contains("ALARM"), "{report}");
    fixture.run_probe(PROBE);
    wait_for("the spindle warning", Duration::from_secs(15), || {
        fixture.snapshot().is_some_and(|s| s.to_string().contains("PROBE_ARMED_WHILE_CUTTING"))
    });
}
