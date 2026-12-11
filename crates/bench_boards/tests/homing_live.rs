//! Plan 03 step 3.10 with the real firmware: homing completes because the machine model drives the endstop
//! inputs through the same loop the simulator process runs (records -> `Pipeline` -> `Simulation` -> input
//! overrides and grants -> record channel). The card is generated from the bundled mill definition, so config and
//! model agree by construction; `grbl_mode` is on for mills, where `$H` homes (G28 goes to a stored position).
//! Ignored by default (needs the real firmware); run with `--ignored --nocapture`.
#![allow(unsafe_code)]
mod live;

use bench_boards::harness::{http_answers, ws_console, FleetRunner};
use bench_config::{BoardDefinition, PortMap, SdBacking, SimulatorSetup};
use bench_ingest::pipeline::{Pipeline, PipelineConfig};
use bench_machine::ENDSTOP_REACTION_ALLOWANCE;
use bench_simulator::run::{pump, Simulation};
use bench_simulator::sink::PipelineSink;
use bench_types::{BoardId, NullLogger};
use live::{card_root, definition, firmware, free_base, generated_card};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Allowed difference between the firmware column and `M114`, mm (a few steps).
const COLUMN_TOLERANCE: f64 = 0.02;

/// What the simulation thread publishes for the test thread.
#[derive(Default, Clone, Debug)]
struct Seen {
    homed: Vec<bool>,
    positions: Vec<f64>,
    /// The snapshot's firmware column per axis.
    firmware: Vec<f64>,
    state: String,
    overrides: u64,
    events: u64,
}

/// What one homing run ended with.
struct Homed {
    /// The model once it came to rest after the homing command.
    at_home: Seen,
    seen: Seen,
    console: String,
}

/// Boots the generated card of `template`, sends `commands[0]` (the homing command), waits until the model says
/// every axis is homed, sends the rest, and returns what the model and the console said.
fn home(template: &'static str, edit: &dyn Fn(String) -> String, commands: &[&str], salt: u64) -> Homed {
    let def = definition(template);
    let root = card_root(&format!("homing-{template}"), &generated_card(&def, edit));
    let fleet = FleetRunner::start(
        &firmware(),
        root.to_str().unwrap(),
        1,
        free_base(salt),
        3,
        Duration::from_mins(10),
    )
    .unwrap_or_else(|e| panic!("start: {e}"));
    let (http, ws) = (fleet.http[0], fleet.ws[0]);
    // The pipeline owns a duplicate; the fleet keeps (and never reads) its own end.
    // SAFETY: plain dup of a descriptor the fleet holds open.
    let fd = unsafe { libc::dup(fleet.channels[0].raw_fd()) };
    assert!(fd >= 0);
    let board = BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: def.machine_id.clone(),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: true,
    };
    let json =
        SimulatorSetup { machine_revision: None, definition: def, boards: vec![board] }.to_json().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (stop2, seen2) = (Arc::clone(&stop), Arc::clone(&seen));
    let sim_thread = std::thread::spawn(move || {
        let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
        let mut sim = Simulation::new("m", 1, Arc::new(NullLogger));
        sim.configure(template, 1, &json);
        let slot = sim.attach("board0", 1).expect("slot");
        pipeline.attach(slot, 1, fd, None);
        let started = Instant::now();
        let mut published = Instant::now();
        while !stop2.load(Ordering::SeqCst) {
            let wall = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            // As the simulator's control loop does: one short wait, then every queued item without blocking.
            std::thread::sleep(Duration::from_millis(5));
            pump(&mut sim, &mut || rx.try_recv().ok(), &mut PipelineSink(&pipeline), wall);
            if published.elapsed() < Duration::from_millis(50) {
                continue;
            }
            published = Instant::now();
            let state = format!("{:?}", sim.session_state());
            let snapshot = sim.snapshot(Instant::now());
            if let (Some(m), Ok(mut s)) = (sim.machine_state(), seen2.lock()) {
                s.homed.clone_from(&m.homed);
                s.positions.clone_from(&m.axis_positions);
                s.state = state;
                s.firmware = snapshot
                    .machine
                    .map(|m| m.axes.iter().map(|a| a.firmware_position).collect())
                    .unwrap_or_default();
                s.overrides = snapshot.counters.overrides;
                s.events = snapshot.counters.events;
            }
        }
        pipeline.stop();
    });
    let mut fleet = fleet;
    let read = |seen: &Arc<Mutex<Seen>>| seen.lock().map(|s| s.clone()).unwrap_or_default();
    let boot = Instant::now() + Duration::from_secs(90);
    while !http_answers(http) {
        for output in &mut fleet.outputs {
            output.drain();
        }
        assert!(Instant::now() < boot, "board never answered HTTP; {:?}; {}", read(&seen), fleet.describe());
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut answers = ws_console(ws, &commands[..1], Duration::from_secs(5));
    let end = Instant::now() + Duration::from_mins(4);
    while Instant::now() < end && !read(&seen).homed.iter().all(|h| *h) {
        fleet.outputs[0].drain();
        std::thread::sleep(Duration::from_millis(100));
    }
    let at_home = settle(&mut fleet, &seen);
    answers.push_str(&ws_console(ws, &commands[1..], Duration::from_secs(10)));
    settle(&mut fleet, &seen);
    // The firmware's own position once at rest, on a fresh console connection.
    answers.push_str(&ws_console(ws, &["M114"], Duration::from_secs(5)));
    let last = read(&seen);
    println!(
        "HOMING {template} seen={last:?} console={answers:?} board_console={:?}",
        fleet.outputs[0].lines()
    );
    stop.store(true, Ordering::SeqCst);
    sim_thread.join().unwrap();
    assert!(fleet.stop(), "clean stop; console said {answers:?}");
    drop(fleet);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        last.homed,
        [true, true, true],
        "the firmware homed every axis; {last:?}; console {answers:?}"
    );
    assert!(last.overrides > 0, "the model wrote endstop overrides");
    let lower = answers.to_lowercase();
    assert!(!lower.contains("fail") && !lower.contains("alarm"), "console {answers:?}");
    Homed { at_home, seen: last, console: answers }
}

/// Waits until the model's positions have not changed for five seconds (at most three minutes).
fn settle(fleet: &mut FleetRunner, seen: &Arc<Mutex<Seen>>) -> Seen {
    let read = || seen.lock().map(|s| s.clone()).unwrap_or_default();
    let end = Instant::now() + Duration::from_mins(3);
    let mut quiet_since = Instant::now();
    let mut previous = read().positions;
    while Instant::now() < end && quiet_since.elapsed() < Duration::from_secs(5) {
        fleet.outputs[0].drain();
        std::thread::sleep(Duration::from_millis(200));
        let now = read().positions;
        if now != previous {
            previous = now;
            quiet_since = Instant::now();
        }
    }
    read()
}

#[test]
#[ignore = "needs the real firmware"]
fn homing_completes_against_the_machine_models_endstops() {
    let run = home("mill_3axis_300", &|c| c, &["$H", "M119", "M114"], 0x40e1);
    // M114 reports zero on every axis; the bench's firmware column must say the same.
    assert!(run.console.contains("X:0.0000 Y:0.0000 Z:0.0000"), "{:?}", run.console);
    for (axis, column) in run.seen.firmware.iter().enumerate() {
        assert!(column.abs() < COLUMN_TOLERANCE, "firmware column {axis}: {column}");
    }
}

/// Plan 03 step 3.15: the linear delta homes on its tower endstops at the default `slow_rate`, the bench and
/// firmware columns agree after `G28`, and a later move puts the model where the firmware was told to go. The
/// tolerance is `ENDSTOP_REACTION_ALLOWANCE`: the firmware polls its endstops every 10 ms and the simulator
/// answers within its 5 ms loop turn (0.05 mm measured; the firmware's default Z speed limit of 5 mm/s caps the delta approach,
/// so a 10 mm/s approach is not exercised here).
#[test]
#[ignore = "needs the real firmware"]
fn linear_delta_homes_and_moves_where_the_firmware_says() {
    let commands = ["G28", "M114", "G1 X30 Y-20 Z100 F6000", "M400"];
    let run = home("delta_printer_r120", &|c| c, &commands, 0x40e2);
    println!("HOMED console={:?} at_home={:?}", run.console, run.at_home);
    assert_eq!(run.at_home.firmware.len(), 3, "{:?}", run.at_home);
    // The firmware column says what M114 says at home; the bench column differs from it by the overshoot.
    for (axis, firmware) in [0.0, 0.0, 295.0].into_iter().enumerate() {
        let (bench, column) = (run.at_home.positions[axis], run.at_home.firmware[axis]);
        println!("OVERSHOOT axis {axis}: bench {bench} column {column} M114 {firmware}");
        assert!((column - firmware).abs() < COLUMN_TOLERANCE, "column {axis}: {column} vs M114 {firmware}");
        assert!((bench - firmware).abs() < ENDSTOP_REACTION_ALLOWANCE, "axis {axis}: {bench} vs {firmware}");
    }
    for (axis, want) in [30.0, -20.0, 100.0].into_iter().enumerate() {
        let got = run.seen.positions[axis];
        assert!((got - want).abs() < ENDSTOP_REACTION_ALLOWANCE, "axis {axis} at {want}: {got}");
        let column = run.seen.firmware[axis];
        assert!((column - want).abs() < COLUMN_TOLERANCE, "firmware column {axis}: {column}");
    }
    // The firmware itself reports its home height (it retracts 5 mm from the switches) and then the target.
    for report in ["Z:295.0000", "X:30.0000 Y:-20.0000 Z:100.0000"] {
        assert!(run.console.contains(report), "M114 should report {report}: {:?}", run.console);
    }
}
