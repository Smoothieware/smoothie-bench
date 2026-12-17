//! Fast board versus real firmware on the simulator side (plan 31): the face-mill and pocket program
//! (`crates/bench_boards/tests/face_pocket_live.rs`) recorded from the real firmware
//! (`fixtures/streams/fw_face_pocket.sbrec.zst`, step records) and from the fast board
//! (`fixtures/streams/fast_face_pocket.sbrec.zst`, whole-move records, written by `fast_live.rs` with
//! `FAST_LIVE_OUT`) is replayed into the same 12 x 12 x 5 mm stock:
//!
//! - in Full resolution both remove the analytic volume within 0.5 % (face 72 mm³ + pocket 184.549 mm³); in Full
//!   and in Optimized resolution the fast replay's volume is within 0.5 % of the exact replay's;
//! - the fast replay is deterministic (same checksum on two runs and on 1 and 8 edit threads);
//! - `BENCH` lines give the events, wall time and removed volume of each replay (best of three).
#![allow(clippy::float_cmp)]
use bench_config::{machine_template, BoardDefinition, PortMap, SdBacking, SimulatorSetup};
use bench_ingest::event::BenchEvent;
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::{BoardId, NullLogger};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MACHINE: &str = "mill_3axis_300";
/// Face (12 x 12 x 0.5) plus pocket ((16 + 16 x 3 + 9 pi) x 2), mm³.
const ANALYTIC_MM3: f64 = 72.0 + (64.0 + 9.0 * std::f64::consts::PI) * 2.0;
/// Stock volume, mm³.
const STOCK_MM3: f64 = 12.0 * 12.0 * 5.0;

fn events(name: &str) -> Vec<BenchEvent> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams").join(name);
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events
}

struct Outcome {
    removed_mm3: f64,
    checksum: u64,
    wall: Duration,
}

/// Replays `events` over the stock (top 1 mm under the tool tip at the start) in `mode` with `threads` edit
/// threads.
fn run(events: &[BenchEvent], mode: &str, threads: usize) -> Outcome {
    let def = machine_template(MACHINE).unwrap().definition().unwrap();
    let board = BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: def.machine_id.clone(),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    };
    let json =
        SimulatorSetup { machine_revision: None, boards: vec![board], definition: def }.to_json().unwrap();
    let mut sim = Simulation::new(MACHINE, 1, Arc::new(NullLogger));
    sim.host_mut().set_threads(threads);
    sim.configure(MACHINE, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "stock",
        "name": "Face and pocket stock",
        "shape": { "kind": "box", "size_mm": [12.0, 12.0, 5.0] },
        "origin_in_machine_mm": [tip.x, tip.y - 6.0, tip.z - 6.0],
        "material": "aluminium_6061",
        "pitch_mm": 0.1,
        "resolution_mode": mode,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("stock created");
    let started = Instant::now();
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let wall = started.elapsed();
    let checksum = sim.host_mut().workpiece().expect("workpiece").checksum();
    let summary = sim.host_mut().summary(Instant::now() + Duration::from_secs(2)).expect("summary");
    Outcome { removed_mm3: STOCK_MM3 - summary.volume_mm3, checksum, wall }
}

/// Best wall time of three runs (the outcome of the last).
fn best_of_three(events: &[BenchEvent], mode: &str) -> Outcome {
    let mut best = run(events, mode, 4);
    for _ in 0..2 {
        let next = run(events, mode, 4);
        assert_eq!(next.checksum, best.checksum, "{mode}: replays differ");
        if next.wall < best.wall {
            best = next;
        }
    }
    best
}

#[test]
fn fast_and_exact_recordings_remove_the_same_analytic_volume() {
    let exact = events("fw_face_pocket.sbrec.zst");
    let fast = events("fast_face_pocket.sbrec.zst");
    for mode in ["full", "optimized"] {
        let e = best_of_three(&exact, mode);
        let f = best_of_three(&fast, mode);
        for (name, n, o) in [("exact", exact.len(), &e), ("fast", fast.len(), &f)] {
            println!(
                "BENCH sim_face_pocket {name} {mode} events={n} wall_ms={:.2} removed_mm3={:.3} analytic_mm3={ANALYTIC_MM3:.3}",
                o.wall.as_secs_f64() * 1e3,
                o.removed_mm3
            );
        }
        println!(
            "BENCH sim_face_pocket ratio {mode} events={:.1}x wall={:.1}x",
            exact.len() as f64 / fast.len() as f64,
            e.wall.as_secs_f64() / f.wall.as_secs_f64()
        );
        // Optimized mode keeps coarse cells away from the view, so its volume is only compared between the two
        // recordings (face_pocket.rs checks Optimized against Full by switching modes).
        for (name, o) in [("exact", &e), ("fast", &f)].into_iter().filter(|_| mode == "full") {
            assert!(
                (o.removed_mm3 - ANALYTIC_MM3).abs() <= 0.005 * ANALYTIC_MM3,
                "{name} {mode}: removed {} vs analytic {ANALYTIC_MM3}",
                o.removed_mm3
            );
        }
        assert!(
            (f.removed_mm3 - e.removed_mm3).abs() <= 0.005 * ANALYTIC_MM3,
            "{mode}: fast removed {} vs exact {}",
            f.removed_mm3,
            e.removed_mm3
        );
    }
}

#[test]
fn the_fast_replay_is_deterministic_across_threads() {
    let fast = events("fast_face_pocket.sbrec.zst");
    let reference = run(&fast, "full", 1).checksum;
    for threads in [1, 8] {
        assert_eq!(run(&fast, "full", threads).checksum, reference, "{threads} threads");
    }
}
