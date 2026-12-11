//! Milestone M3 exit criteria on the real-firmware face-mill and pocket recording
//! (`fixtures/streams/fw_face_pocket.sbrec.zst`, program in `crates/bench_boards/tests/face_pocket_live.rs`):
//!
//! - the replayed program removes the analytic volume within 0.5 % (face 72 mm³ + pocket 184.549 mm³);
//! - `checksum()` is identical across two replays, across feeding chunk sizes and at 1 and 8 edit threads;
//! - PG3: a replay on 4 threads takes at most half of the recorded time (asserted in release builds, the
//!   configuration the performance gates are defined for; debug builds print the ratio);
//! - a simulator process killed with SIGKILL mid-job and restarted by its supervisor ends with the same workpiece
//!   hash as an uninterrupted run (crash journal recovery, spec 01 1.10).
#![allow(clippy::float_cmp)] // tests assert exact values of a deterministic computation
use bench_config::{
    machine_template, BoardDefinition, MachineDefinition, PortMap, SdBacking, SimulatorSetup,
};
use bench_ingest::event::BenchEvent;
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_server::live::{self, Source};
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::workpiece::WorkpieceSummary;
use bench_types::{BoardId, LogEvent, NullLogger, RecordingLogger};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MACHINE: &str = "mill_3axis_300";
/// Face (12 x 12 x 0.5) plus pocket ((16 + 16 x 3 + 9 pi) x 2), mm³.
const ANALYTIC_MM3: f64 = 72.0 + (64.0 + 9.0 * std::f64::consts::PI) * 2.0;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture() -> PathBuf {
    root().join("fixtures/streams/fw_face_pocket.sbrec.zst")
}

fn events() -> Vec<BenchEvent> {
    let data = std::fs::read(fixture()).unwrap_or_else(|e| panic!("{}: {e}", fixture().display()));
    let recording = sbrec::read(data.as_slice()).expect("fixture parses");
    replay(&recording, ReplayMode::AsFastAsPossible).events
}

fn mill() -> MachineDefinition {
    machine_template(MACHINE).unwrap().definition().unwrap()
}

fn board0(def: &MachineDefinition) -> BoardDefinition {
    BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: def.machine_id.clone(),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    }
}

/// The stock request: 12 x 12 x 5 mm, its top 1 mm under the tool tip at the start, X from the tip, Y centred
/// on it (the program is symmetric in Y, so the table's Y direction does not matter). Full mode: the volume
/// gates measure milling at full resolution (an Optimized run is checked against it separately).
fn stock_json(tip: [f64; 3]) -> String {
    stock_json_in(tip, "full")
}

fn stock_json_in(tip: [f64; 3], mode: &str) -> String {
    serde_json::json!({
        "id": "stock",
        "name": "Face and pocket stock",
        "shape": { "kind": "box", "size_mm": [12.0, 12.0, 5.0] },
        "origin_in_machine_mm": [tip[0], tip[1] - 6.0, tip[2] - 6.0],
        "material": "aluminium_6061",
        "pitch_mm": 0.1,
        "resolution_mode": mode,
    })
    .to_string()
}

/// A configured simulation with board0 attached at the recording's generation; returns it and the tool tip in
/// the part frame before the program moves.
fn simulation(events: &[BenchEvent], threads: usize) -> (Simulation, [f64; 3]) {
    let def = mill();
    let json = SimulatorSetup { machine_revision: None, boards: vec![board0(&def)], definition: def }
        .to_json()
        .unwrap();
    let mut sim = Simulation::new(MACHINE, 1, Arc::new(NullLogger));
    sim.host_mut().set_threads(threads);
    sim.configure(MACHINE, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    (sim, tip.to_array())
}

struct Outcome {
    summary: WorkpieceSummary,
    checksum: u64,
    wall: Duration,
}

/// Replays the fixture into a fresh simulation with a stock, `chunk` events per item.
fn run(events: &[BenchEvent], threads: usize, chunk: usize) -> Outcome {
    let (sim, outcome) = run_in(events, threads, chunk, "full");
    drop(sim);
    outcome
}

fn run_in(events: &[BenchEvent], threads: usize, chunk: usize, mode: &str) -> (Simulation, Outcome) {
    let (mut sim, tip) = simulation(events, threads);
    sim.command(&ControlCommand::CreateWorkpiece(stock_json_in(tip, mode)), 0).expect("stock created");
    let started = Instant::now();
    for part in events.chunks(chunk) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let wall = started.elapsed();
    let checksum = sim.host_mut().workpiece().expect("workpiece").checksum();
    // A summary after a quiet second recomputes its checksum.
    let summary = sim.host_mut().summary(Instant::now() + Duration::from_secs(2)).expect("summary");
    (sim, Outcome { summary, checksum, wall })
}

/// Invariant I2 end to end: the same program cut in Optimized mode (coarse cells), then switched to Full,
/// rebuilds every cell from the op log to exactly the Full run's tiles and volume.
#[test]
fn an_optimized_run_switched_to_full_equals_the_full_run() {
    let events = events();
    let (mut full_sim, full) = run_in(&events, 4, 256, "full");
    let full_bytes = full_sim.host_mut().workpiece().expect("workpiece").stats().memory_bytes;
    drop(full_sim);
    let (mut sim, optimized) = run_in(&events, 4, 256, "optimized");
    let host = sim.host_mut();
    let coarse = host.workpiece().expect("workpiece");
    println!("optimized levels in use: {:?}", coarse.cell_levels().levels_in_use().collect::<Vec<_>>());
    // Plan 12 AR-28 end-to-end comparison (informational: this fixture's stock is a single cell).
    println!(
        "optimized vs full replay: wall {:.1} ms vs {:.1} ms (speed-up {:.2}), tiles {} B vs {} B",
        optimized.wall.as_secs_f64() * 1e3,
        full.wall.as_secs_f64() * 1e3,
        full.wall.as_secs_f64() / optimized.wall.as_secs_f64().max(1e-9),
        coarse.stats().memory_bytes,
        full_bytes
    );
    host.resolution_command(r#"{"type":"set_policy","patch":{"mode":"full"}}"#, 10_000)
        .expect("switch to full");
    let switched = host.workpiece().expect("workpiece").checksum();
    assert_eq!(switched, full.checksum, "Optimized switched to Full equals the Full run");
    let summary = host.summary(Instant::now() + Duration::from_secs(2)).expect("summary");
    // The Full run sums per-edit reports, the switched run measures its tiles: equal to well under 0.5 %.
    let (got, want) = (summary.removed_mm3, full.summary.removed_mm3);
    assert!((got - want).abs() < 1e-3, "removed {got} vs {want}");
}

#[test]
fn cutting_unheld_stock_warns_once() {
    let events = events();
    let (mut sim, tip) = simulation(&events, 2);
    sim.command(&ControlCommand::CreateWorkpiece(stock_json(tip)), 0).expect("stock created");
    let patch = r#"{"is_held":false}"#.into();
    sim.command(&ControlCommand::UpdateWorkpiece { id: "stock".into(), patch }, 0).expect("unheld");
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let warnings = sim.snapshot(Instant::now()).warnings;
    assert_eq!(warnings.iter().filter(|w| w.code == "WKS_PART_NOT_HELD").count(), 1, "{warnings:?}");
}

#[test]
fn turning_stock_keeps_it_unheld_and_accepts_any_angle() {
    let events = events();
    let (mut sim, tip) = simulation(&events, 2);
    sim.command(&ControlCommand::CreateWorkpiece(stock_json(tip)), 0).expect("stock created");
    for patch in [r#"{"is_held":false}"#, r#"{"orientation_deg":[0,0,1]}"#] {
        let command = ControlCommand::UpdateWorkpiece { id: "stock".into(), patch: patch.into() };
        sim.command(&command, 0).expect("accepted");
    }
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let warnings = sim.snapshot(Instant::now()).warnings;
    assert_eq!(warnings.iter().filter(|w| w.code == "WKS_PART_NOT_HELD").count(), 1, "{warnings:?}");
}

#[test]
fn face_and_pocket_remove_the_analytic_volume() {
    let events = events();
    let out = run(&events, 4, 256);
    let removed = out.summary.removed_mm3;
    let by_volume = 720.0 - out.summary.volume_mm3;
    println!("removed {removed:.3} mm³ (volume difference {by_volume:.3}), analytic {ANALYTIC_MM3:.3}");
    assert!((removed - ANALYTIC_MM3).abs() <= 0.005 * ANALYTIC_MM3, "removed {removed} vs {ANALYTIC_MM3}");
    assert!((by_volume - ANALYTIC_MM3).abs() <= 0.005 * ANALYTIC_MM3, "volume {by_volume} vs {ANALYTIC_MM3}");
    assert_eq!(out.summary.checksum, format!("{:016x}", out.checksum));
}

#[test]
fn checksum_is_identical_across_replays_chunks_and_threads() {
    let events = events();
    let reference = run(&events, 1, 256).checksum;
    for (threads, chunk) in [(1, 256), (8, 256), (8, 7), (4, 1024), (16, 256)] {
        let got = run(&events, threads, chunk).checksum;
        assert_eq!(got, reference, "{threads} threads, {chunk} events per item");
    }
}

#[test]
#[allow(clippy::cast_precision_loss)]
fn pg3_replay_takes_at_most_half_the_recorded_time_on_4_threads() {
    let events = events();
    let recorded_us = events.last().unwrap().time.0 - events[0].time.0;
    let load = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok());
    let cores = std::fs::read_to_string("/proc/cpuinfo")
        .map_or(0, |text| text.lines().filter(|line| line.starts_with("processor")).count());
    let quiet = load.is_some_and(|load| cores > 0 && load <= cores as f64 / 2.0);
    println!("PG3 environment: one-minute load {load:?}, logical cores {cores}, quiet {quiet}");
    let wall = (0..3).map(|_| run(&events, 4, 256).wall).min().unwrap();
    let ratio = wall.as_secs_f64() / (recorded_us as f64 / 1e6);
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(peak) = status.lines().find(|line| line.starts_with("VmHWM:")) {
            println!("PG3 test process peak resident memory: {peak}");
        }
    }
    println!(
        "PG3 replay {:.1} ms for {:.1} s recorded: ratio {ratio:.4} (gate 0.5)",
        wall.as_secs_f64() * 1e3,
        recorded_us as f64 / 1e6
    );
    if cfg!(debug_assertions) {
        println!("PG3 not asserted in a debug build (run with --release)");
    } else {
        assert!(ratio <= 0.5, "PG3: ratio {ratio}");
    }
}

/// `ps`-free lookup of the simulator child whose command line names `marker`.
fn simulator_pid(marker: &str) -> Option<u32> {
    std::fs::read_dir("/proc").ok()?.filter_map(Result::ok).find_map(|entry| {
        let pid = entry.file_name().to_str()?.parse::<u32>().ok()?;
        let cmdline = std::fs::read(entry.path().join("cmdline")).ok()?;
        let text = String::from_utf8_lossy(&cmdline);
        (text.contains("smoothie-bench-sim") && text.contains(marker)).then_some(pid)
    })
}

/// Runs the fixture through a real simulator process (main's live session, paced at 4x the recorded time);
/// with `kill`, SIGKILLs the simulator once some material was removed. Returns the replay hash the (last)
/// simulator logged and the final snapshot summary.
fn process_run(name: &str, kill: bool, verify_seek: bool) -> (String, WorkpieceSummary, usize) {
    let data = std::env::temp_dir().join(format!("sb-m3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    std::fs::copy(
        root().join(format!("crates/bench_config/templates/{MACHINE}/machine.toml")),
        data.join("machines").join(format!("{MACHINE}.toml")),
    )
    .unwrap();
    let (_, tip) = simulation(&events(), 1);
    let stock = data.join("stock.json");
    std::fs::write(&stock, stock_json(tip)).unwrap();
    let logger = Arc::new(RecordingLogger::default());
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench-sim"));
    let args = vec![format!("--stock={}", stock.display()), "--replay-speed=4".to_owned()];
    let session = live::start(&data, MACHINE, &binary, &Source::Replay(fixture()), &args, logger.clone())
        .expect("live session");
    let marker = stock.display().to_string();
    let deadline = Instant::now() + Duration::from_mins(2);
    let mut killed = 0;
    let finished = |logger: &RecordingLogger| {
        logger.events().into_iter().rev().find_map(|(_, e)| match e {
            LogEvent::ReplayFinished { hash, .. } if !hash.is_empty() => Some(hash),
            _ => None,
        })
    };
    while Instant::now() < deadline && finished(&logger).is_none() {
        let removed =
            session.handle.latest().and_then(|s| s.workpiece.clone()).map_or(0.0, |w| w.removed_mm3);
        if kill && killed == 0 && removed > 20.0 {
            let pid = simulator_pid(&marker).expect("simulator process");
            let status =
                std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status().unwrap();
            assert!(status.success());
            killed += 1;
            println!("{name}: killed simulator {pid} at {removed:.1} mm³ removed");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let hash = finished(&logger).expect("the simulator logged the end of the replay");
    // Let the last snapshot (with its idle checksum) arrive.
    std::thread::sleep(Duration::from_millis(1500));
    let summary =
        session.handle.latest().and_then(|s| s.workpiece.clone()).expect("workpiece in the snapshot");
    if verify_seek {
        let end = session.handle.latest().unwrap().session.max_sim_time_us;
        let seek = |sim_time_us| {
            session
                .handle
                .commands
                .send(ControlCommand::Seek { sim_time_us })
                .blocking_recv()
                .unwrap()
                .unwrap();
            session.handle.latest().unwrap()
        };
        let start = seek(0);
        assert!(start.session.is_paused);
        let stock = start.workpiece.as_ref().unwrap();
        assert!(stock.epoch > summary.epoch);
        assert_eq!(stock.removed_mm3, 0.0);
        assert_ne!(stock.checksum, summary.checksum);
        let rebuilt = seek(end);
        assert_eq!(rebuilt.sim_time_us, end);
        assert!(rebuilt.session.is_paused);
        std::thread::sleep(Duration::from_millis(1500));
        let rebuilt = session.handle.latest().and_then(|s| s.workpiece.clone()).unwrap();
        assert_eq!(rebuilt.checksum, summary.checksum);
        assert_eq!(rebuilt.volume_mm3, summary.volume_mm3);
    }
    session.stop();
    let _ = std::fs::remove_dir_all(&data);
    (hash, summary, killed)
}

#[test]
fn a_simulator_killed_mid_job_ends_with_the_uninterrupted_hash() {
    let (clean_hash, clean, _) = process_run("clean", false, true);
    let (hash, recovered, killed) = process_run("killed", true, false);
    assert_eq!(killed, 1, "the simulator was killed once mid-job");
    assert!(recovered.removed_mm3 < ANALYTIC_MM3 * 1.005 && recovered.removed_mm3 > ANALYTIC_MM3 * 0.995);
    assert_eq!(hash, clean_hash, "replay hash after recovery");
    assert_eq!(recovered.checksum, clean.checksum, "snapshot checksum after recovery");
    assert_eq!(recovered.version, clean.version, "workpiece version after recovery");
}
