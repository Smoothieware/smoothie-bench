//! Part of `session_lifecycle`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn live_solenoid_plotter_draws_while_the_solenoid_is_on() {
    const SESSION: &str = "/api/v1/sessions/live_plotter_a3";
    const STATE: &str = "/api/v1/sessions/live_plotter_a3/state";
    const STOCK: &str = "/api/v1/sessions/live_plotter_a3/workpieces";
    let data = Data(std::env::temp_dir().join(format!("sb-live-sol-{}", std::process::id())));
    fs::create_dir(&data.0).unwrap();
    let machines = data.0.join("machines");
    fs::create_dir(&machines).unwrap();
    let template = include_str!("../../../../bench_config/templates/plotter_a3/machine.toml");
    let (head, tail) = template.split_once("[[peripherals]]\ntype = \"servo\"").unwrap();
    let (_, tail) = tail.split_once("[[inputs]]").unwrap();
    let relay = "[[peripherals]]\ntype = \"relay\"\nperipheral_id = \"pen_lift\"\nattached_to = \"printhead\"\noutput_pin = \"PI4\"\npurpose = \"pen_solenoid\"\n\n";
    fs::write(machines.join("plotter_a3.toml"), format!("{head}{relay}[[inputs]]{tail}")).unwrap();
    let (api, base) = (free_ports(1, 0x0c36), free_ports(2, 0x0c48));
    let _server = start(&data.0, api, &["--board-port-base".into(), base.to_string()]);
    wait_for("the simulator API", Duration::from_secs(10), || get_json(api, "/api/v1/settings").is_some());
    let board = json!({"board_id": "board0", "machine_id": "plotter_a3", "name": "board0"});
    call(api, "POST", "/api/v1/boards", Some(&board.to_string()), 201);
    let path = data.0.join("fleet/board0/sd/config.ini");
    let config = fs::read_to_string(&path).unwrap();
    let (before, after) = config.split_once("pen_lift.enable").unwrap();
    let (_, after) = after.split_once("[network]").unwrap();
    let switch = "pen.enable = true\npen.input_on_command = M3\npen.input_off_command = M5\npen.output_pin = PI4\npen.output_type = digital\n\n";
    fs::write(path, format!("{before}{switch}[network]{after}")).unwrap();
    call(api, "POST", "/api/v1/boards/board0/start", Some("{}"), 202);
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
        "M5",
        "G4 P200",
        "G0 X3 F3000",
        "M400",
        "M3",
        "G4 P200",
        "G1 X5 F600",
        "G1 Y5 F600",
        "M400",
        "M5",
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
