use super::{free_ports, get_json, http_answers, request, start, wait_for, ws_console};
use bench_config::{definition::EndstopBasis, MachineDefinition};
use bench_types::PinIndex;
use bench_wire::event::BenchEventKind;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const MILL: &str = include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml");
const COREXY: &str = include_str!("../../../bench_config/templates/corexy_printer_250/machine.toml");
const DELTA: &str = include_str!("../../../bench_config/templates/delta_printer_r120/machine.toml");

struct TestCase<'a> {
    definition: MachineDefinition,
    debounce_ms: u32,
    pins: &'a [&'a str],
    expected: [f64; 3],
    steps: [f64; 3],
    maximum_rates: [f64; 3],
}

fn seeded(template: &str, ranges: &str) -> MachineDefinition {
    toml::from_str(&template.replace(
        "[power_on]",
        &format!("[power_on]\nseeded_actuator_positions = {{ seed = 7, ranges = [{ranges}] }}"),
    ))
    .unwrap()
}

#[test]
#[ignore = "needs the pinned firmware"]
fn pinned_corexy_homing_with_firmware_debounce() {
    verify(TestCase {
        definition: seeded(COREXY, "[0, 5.0, 6.0], [1, -0.5, 0.5], [2, 2.0, 3.0]"),
        debounce_ms: 13,
        pins: &["PD0", "PI1", "PI0"],
        expected: [0.0, 0.0, 0.0],
        steps: [1.0 / 80.0, 1.0 / 80.0, 1.0 / 400.0],
        // The firmware defaults to z_axis_max_speed = 300 mm/min, independently of slow_rate.
        maximum_rates: [10.0, 10.0, 5.0],
    });
}

#[test]
#[ignore = "needs the pinned firmware"]
fn pinned_linear_delta_homing_with_unequal_tower_starts() {
    verify(TestCase {
        definition: seeded(DELTA, "[0, 516.0, 517.0], [1, 516.0, 517.0], [2, 516.0, 517.0]"),
        debounce_ms: 0,
        pins: &["PD0", "PI1", "PI0"],
        expected: [0.0, 0.0, 300.0],
        steps: [1.0 / 160.0; 3],
        maximum_rates: [5.0; 3],
    });
}

#[test]
#[ignore = "needs the pinned firmware"]
fn pinned_shared_machine_rejects_a_second_live_board() {
    let machine = "mill_3axis_300";
    let data = std::env::temp_dir().join(format!("sb-homing-limit-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    fs::write(data.join(format!("machines/{machine}.toml")), MILL).unwrap();
    let (api, base) = (free_ports(1, 0x8831), free_ports(4, 0x4822));
    let server = start(&data, api, &["--board-port-base".into(), base.to_string()]);
    wait_for("the simulator API", Duration::from_secs(10), || get_json(api, "/api/v1/settings").is_some());
    create_board(api, "board0", machine);
    let response = request(api, "/api/v1/boards/board0/start", Some("{}")).unwrap();
    assert!(response.starts_with("HTTP/1.1 202 "), "{response}");
    wait_for("the first firmware board", Duration::from_secs(90), || http_answers(base));
    create_board(api, "board1", machine);
    let response = request(api, "/api/v1/boards/board1/start", Some("{}")).unwrap();
    assert!(
        response.starts_with("HTTP/1.1 409 ") && response.contains("multi_board_unsupported"),
        "{response}"
    );
    drop(server);
    fs::remove_dir_all(&data).unwrap();
}

fn create_board(api: u16, board: &str, machine: &str) {
    let create = request(
        api,
        "/api/v1/boards",
        Some(
            &json!({
                "board_id": board, "machine_id": machine, "name": board,
            })
            .to_string(),
        ),
    )
    .unwrap();
    assert!(create.starts_with("HTTP/1.1 201 "), "{create}");
}

#[allow(clippy::needless_pass_by_value)] // the helper consumes its fixture
fn verify(case: TestCase<'_>) {
    let machine = case.definition.machine_id.as_str();
    let data = std::env::temp_dir().join(format!("sb-homing-{machine}-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    fs::write(data.join(format!("machines/{machine}.toml")), toml::to_string(&case.definition).unwrap())
        .unwrap();
    let (api, base) = (free_ports(1, 0x7841), free_ports(4, 0x4821));
    let server = start(&data, api, &["--board-port-base".into(), base.to_string()]);
    wait_for("the simulator API", Duration::from_secs(10), || get_json(api, "/api/v1/settings").is_some());
    create_board(api, "board0", machine);
    let vertical_delta =
        matches!(case.definition.kinematics, bench_config::definition::KinematicsDefinition::Delta(_));
    if case.debounce_ms > 0 || vertical_delta {
        let path = data.join("fleet/board0/sd/config.ini");
        let config = fs::read_to_string(&path).unwrap();
        assert_eq!(config.matches("[endstops]").count(), 1);
        // Keep the delta at the switch so the physical stopping point can be measured.
        let config = config.replace(
            "[endstops]",
            &format!(
                "[endstops]\ncommon.debounce_ms = {}\ncommon.move_to_origin_after_home = false",
                case.debounce_ms,
            ),
        );
        fs::write(path, config).unwrap();
    }
    let started = request(api, "/api/v1/boards/board0/start", Some("{}")).unwrap();
    assert!(started.starts_with("HTTP/1.1 202 "), "{started}");
    let session = format!("/api/v1/sessions/live_{machine}");
    let state_path = format!("{session}/state");
    let recording = format!("{session}/recording");
    wait_for("all firmware boards and the machine model", Duration::from_secs(90), || {
        http_answers(base)
            && get_json(api, &state_path).is_some_and(|state| state["machine"]["axes"].is_array())
    });
    let started = request(api, &recording, Some(r#"{"action":"start","name":"homing"}"#)).unwrap();
    assert!(started.starts_with("HTTP/1.1 204 "), "{started}");
    let console = ws_console(base + 1, &["$H", "M114.2"], Duration::from_mins(5));
    assert!(!console.contains("ALARM") && !console.contains("ERROR"), "{machine}: {console}");
    let values = console
        .lines()
        .find_map(|line| line.split_once("MCS:"))
        .unwrap_or_else(|| panic!("{machine}: {console}"))
        .1;
    let reports = values
        .split_whitespace()
        .map(|field| field.split_once(':').unwrap().1.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    let stopped = request(api, &recording, Some(r#"{"action":"stop"}"#)).unwrap();
    assert!(stopped.starts_with("HTTP/1.1 204 "), "{stopped}");
    let after = get_json(api, &state_path).unwrap();
    assert!(
        !after["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| { entry["code"] == bench_types::warning::MACHINE_OUT_OF_TRAVEL }),
        "{machine}: {}",
        after["warnings"]
    );
    let axis_states = after["machine"]["axes"].as_array().unwrap();
    assert_eq!(axis_states.len(), 3);
    assert_eq!(reports.len(), 3);
    for (axis, state) in axis_states.iter().enumerate() {
        let reported = reports[axis];
        let step = case.steps[axis];
        let modelled = state["firmware_position"].as_f64().unwrap();
        assert_eq!(state["homed"], true, "{machine}: {axis_states:?}");
        assert!((reported - case.expected[axis]).abs() <= step, "{machine}: {reports:?}");
        assert!((modelled - reported).abs() <= step + 1e-8, "{machine}: {state} vs {reported}");
    }
    let actuators = after["machine"]["actuators"].as_array().unwrap();
    let debounce_periods = f64::from(case.debounce_ms.div_ceil(10));
    for (axis, endstop) in case.definition.endstops.iter().enumerate() {
        let physical = match endstop.position_basis {
            EndstopBasis::Actuator => {
                let id = endstop.actuator.unwrap().0;
                &actuators.iter().find(|row| row["actuator"] == id).unwrap()["position"]
            }
            EndstopBasis::Axis => &axis_states[axis]["position"],
        };
        let overtravel = (physical.as_f64().unwrap() - endstop.trigger_position).abs();
        let step = case.steps[axis];
        let upper = case.maximum_rates[axis] * (0.01005 + debounce_periods * 0.01) + step;
        assert!(overtravel <= upper, "{machine} {}: {overtravel} mm exceeds {upper} mm", endstop.endstop_id);
        println!("{machine} {} physical overtravel: {overtravel:.6} mm", endstop.endstop_id);
    }
    verify_recording(&case, &data);
    println!("{machine} homed with firmware debounce {} ms: {axis_states:?}", case.debounce_ms);
    drop(server);
    fs::remove_dir_all(&data).unwrap();
}

fn verify_recording(case: &TestCase<'_>, data: &Path) {
    let path = data.join("recordings/homing.sbrec");
    let recording = bench_wire::sbrec::read(fs::File::open(&path).unwrap()).unwrap();
    let decoded = bench_wire::replay::replay(&recording, bench_wire::replay::ReplayMode::AsFastAsPossible);
    let (mut armed, mut previous, mut near, mut clear) = (false, None, false, false);
    let (mut arms, mut timings) = (0, 0);
    for event in &decoded.events {
        match event.kind {
            BenchEventKind::HomingCycle { motion, .. } => {
                armed = motion.is_some();
                arms += usize::from(armed);
                previous = None;
            }
            BenchEventKind::HomingDebounce { polls, .. } => {
                assert!(armed);
                assert_eq!(polls, case.debounce_ms.div_ceil(10));
                timings += 1;
            }
            BenchEventKind::PaceReport { held: true, limit, .. } if armed => {
                if let Some(last) = previous {
                    let grant = limit.0 - last;
                    near |= grant == 50;
                    clear |= grant > 50;
                }
                previous = Some(limit.0);
            }
            _ => {}
        }
    }
    assert!(arms > 0);
    assert_eq!(timings, arms);
    assert!(near && clear, "homing must use both longer and near-switch grants");
    let (mut max_application, mut max_read) = (0, 0);
    for (axis, pin) in case.pins.iter().enumerate() {
        let index = PinIndex::from_name(pin).unwrap();
        let observations = decoded
            .events
            .iter()
            .filter_map(|event| match event.kind {
                BenchEventKind::InputObservation(observation)
                    if event.board == 0 && observation.pin == index && observation.level == 1 =>
                {
                    Some(observation)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let applied = observations.iter().filter(|row| !row.first_read).collect::<Vec<_>>();
        assert_eq!(applied.len(), 2, "{pin}: {observations:?}");
        for edge in applied {
            let first_read =
                observations.iter().find(|row| row.first_read && row.command_id == edge.command_id).unwrap();
            let application = edge.observed_at.0.checked_sub(edge.requested_at.0).unwrap();
            let read = first_read.observed_at.0.checked_sub(edge.observed_at.0).unwrap();
            assert!(application <= 50, "{edge:?}");
            assert!(read <= 10_000, "{first_read:?}");
            max_application = max_application.max(application);
            max_read = max_read.max(read);
        }
        if case.debounce_ms > 0 {
            let first_read = observations.last().unwrap().observed_at;
            let motor = if axis == 2 { 2 } else { 0 };
            // A new arm can supersede an earlier arm before the firmware emits a separate disarm.
            let last_step = decoded.events.iter().filter(|event| event.time >= first_read)
                .take_while(|event| !matches!(event.kind, BenchEventKind::HomingCycle { .. }))
                .filter(|event| matches!(event.kind, BenchEventKind::Step { actuator, .. } if actuator.0 == motor))
                .last().unwrap().time;
            let continued = (last_step.0 - first_read.0) as f64;
            let rounded_debounce = f64::from(case.debounce_ms.div_ceil(10)) * 10_000.0;
            let step_period = case.steps[axis] / case.maximum_rates[axis] * 1_000_000.0;
            // Endstop callbacks use the 1 kHz FreeRTOS software timer. The first and final
            // callbacks can each run a tick from their nominal phase. Keep the one-step
            // physical overtravel gate independent of this diagnostic tolerance.
            let callback_jitter = 2_000.0;
            assert!(
                (continued - rounded_debounce).abs() <= step_period + callback_jitter + 50.0,
                "{pin}: {continued} µs"
            );
            println!("{pin} continued stepping for {continued} µs after first active firmware read");
        }
    }
    let held = decoded.recorded_returns.iter().filter(|edge| edge.held_event.is_some()).count();
    assert_eq!(held, 9);
    let bench = std::env::var_os("BENCH_TEST_SERVER")
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench")), PathBuf::from);
    let reproduce = Command::new(bench.with_file_name("smoothie-bench-sim"))
        .arg("verify-inputs")
        .arg(path)
        .arg("--data-dir")
        .arg(data)
        .arg("--strict-packet-position")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&reproduce.stdout);
    assert!(reproduce.status.success(), "{output}\n{}", String::from_utf8_lossy(&reproduce.stderr));
    let summary: Value = serde_json::from_str(output.lines().last().unwrap()).unwrap();
    assert_eq!(summary["recorded_transitions"], 9, "{output}");
    println!("Latest application {max_application} µs, latest first read {max_read} µs. Exact homing replay: {output}");
}
