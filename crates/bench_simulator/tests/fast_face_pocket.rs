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
    // FAST_LIVE_OUT names the firmware recording "exact" rather than "fw".
    let path = match std::env::var_os("FAST_REPLAY_DIR") {
        Some(dir) => Path::new(&dir).join(name.replacen("fw_", "exact_", 1)),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams").join(name),
    };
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
    replay_stock(events, mode, threads, 0.1).1
}

fn replay_stock(events: &[BenchEvent], mode: &str, threads: usize, pitch: f64) -> (Simulation, Outcome) {
    let (sim, volume, checksum, wall) = replay_material(events, MACHINE, threads, |tip| {
        serde_json::json!({
            "id": "stock",
            "name": "Face and pocket stock",
            "shape": { "kind": "box", "size_mm": [12.0, 12.0, 5.0] },
            "origin_in_machine_mm": [tip.x, tip.y - 6.0, tip.z - 6.0],
            "material": "aluminium_6061",
            "pitch_mm": pitch,
            "resolution_mode": mode,
        })
    });
    (sim, Outcome { removed_mm3: STOCK_MM3 - volume, checksum, wall })
}

fn replay_material(
    events: &[BenchEvent],
    machine: &str,
    threads: usize,
    stock_at: impl FnOnce(glam::DVec3) -> serde_json::Value,
) -> (Simulation, f64, u64, Duration) {
    let def = machine_template(machine).unwrap().definition().unwrap();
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
    let mut sim = Simulation::new(machine, 1, Arc::new(NullLogger));
    sim.host_mut().set_threads(threads);
    sim.configure(machine, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let stock = stock_at(tip);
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
    (sim, summary.volume_mm3, checksum, wall)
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

// Phase 32. Reconstruct the same lattice in both modes, even when the visible tiles are coarse.
type Span = (f64, f64);

fn uncovered(source: &[Span], other: &[Span]) -> f64 {
    source
        .iter()
        .map(|&(lo, hi)| {
            let overlap: f64 = other.iter().map(|&(a, b)| (hi.min(b) - lo.max(a)).max(0.0)).sum();
            (hi - lo - overlap).max(0.0)
        })
        .sum()
}

#[test]
fn shifted_pocket_has_equal_volume_but_different_surfaces() {
    let native = [(0.0, 1.0), (2.0, 5.0)];
    let shifted = [(0.0, 2.0), (3.0, 5.0)];
    assert_eq!(uncovered(&native, &native), 0.0);
    assert_eq!(uncovered(&native, &shifted), 1.0);
    assert_eq!(uncovered(&shifted, &native), 1.0);
    assert_eq!(uncovered(&native, &[]), 4.0);
    assert_eq!(uncovered(&[], &native), 0.0);
}

#[test]
#[ignore = "full operation-log reconstruction for the parity report"]
fn measure_face_pocket_rays() {
    for pitch in [0.1, 0.05] {
        measure_pitch(pitch);
    }
}

fn measure_pitch(pitch: f64) {
    for mode in ["full", "optimized"] {
        let (mut native, _) = replay_stock(&events("fw_face_pocket.sbrec.zst"), mode, 1, pitch);
        let (mut fast, _) = replay_stock(&events("fast_face_pocket.sbrec.zst"), mode, 1, pitch);
        compare_rays(&mut native, &mut fast, mode);
    }
}

/// Use the same plate and nozzle placement as fdm_fixtures. Keep ray evaluation outside the timed replay.
#[test]
#[ignore = "set FAST_REPLAY_DIR to the FAST_LIVE_OUT directory from fast_bench fdm_cube"]
fn measure_print_rays() {
    let exact = events("exact_fdm_cube.sbrec.zst");
    let fast = events("fast_fdm_cube.sbrec.zst");
    for mode in ["full", "optimized"] {
        let run_print = |events: &[BenchEvent]| {
            replay_material(events, "corexy_printer_250", 1, |tip| {
                serde_json::json!({
                    "id": "plate", "name": "Build plate",
                    "shape": { "kind": "empty", "size_mm": [10.0, 10.0, 8.0] },
                    "origin_in_machine_mm": [tip.x - 3.5, tip.y - 3.5, tip.z - 20.0],
                    "material": "pla", "pitch_mm": 0.05, "resolution_mode": mode,
                })
            })
        };
        for trial in 0..3 {
            let (left, right) = if trial == 1 {
                let f = run_print(&fast);
                (run_print(&exact), f)
            } else {
                (run_print(&exact), run_print(&fast))
            };
            let (mut e, ev, ec, et) = left;
            let (mut f, fv, fc, ft) = right;
            let report = serde_json::json!({
                "type":"result", "case":"print", "mode":mode, "trial":trial,
                "volume_mm3":[ev,fv], "checksum":[ec,fc],
                "wall_ms":[et.as_secs_f64()*1000.0,ft.as_secs_f64()*1000.0],
                "speedup":et.as_secs_f64()/ft.as_secs_f64(),
            });
            println!("{report}");
            assert!(ev > 0.0 && fv > 0.0);
            if trial == 2 {
                compare_rays(&mut e, &mut f, mode);
                for sim in [&mut e, &mut f] {
                    if mode == "full" {
                        let extruder = sim.host_mut().extruder_views().remove(0);
                        let fed = extruder.filament_used_mm * std::f64::consts::PI * 0.875 * 0.875;
                        let volume = sim.host_mut().workpiece().unwrap().volume().total_mm3;
                        assert!((volume - fed).abs() < 0.03 * fed, "deposited {volume} for {fed} fed");
                    }
                    let wp = sim.host_mut().workpiece().unwrap();
                    let wall = wp.z_ray_exact(100, 70).unwrap();
                    assert_eq!(wall.len(), 1, "{wall:?}");
                    assert!(wall[0].lo.abs() < 1e-4 && (wall[0].hi - 4.0).abs() < 1e-4, "{wall:?}");
                    assert!(wp.z_ray_exact(100, 100).unwrap().is_empty());
                }
            }
        }
    }
}

fn compare_rays(native: &mut Simulation, fast: &mut Simulation, mode: &str) {
    use bench_workpiece::Axis;
    let e = native.host_mut().workpiece().unwrap();
    let f = fast.host_mut().workpiece().unwrap();
    let d = e.dims();
    assert_eq!(d.origin, f.dims().origin);
    assert_eq!(d.extent, f.dims().extent);
    assert_eq!(d.pitch, f.dims().pitch);
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let (width, height) = d.ray_counts(axis, 0);
        let mut missing = 0.0;
        let mut excess = 0.0;
        let mut changed = Vec::new();
        let mut unchanged = Vec::new();
        for b in 0..height {
            for a in 0..width {
                let [left, right] = [e, f].map(|solid| {
                    let last = u64::try_from(solid.op_log().len()).unwrap().checked_sub(1).unwrap();
                    let mut spans = Vec::new();
                    for w in 0..d.layers(axis) {
                        let ray = solid.evaluate_ray_at(axis, 0, a, b, w, last).unwrap();
                        spans.extend(ray.iter().map(|i| (f64::from(i.lo), f64::from(i.hi))));
                    }
                    spans
                });
                let lost = uncovered(&left, &right);
                let extra = uncovered(&right, &left);
                if lost + extra > 0.0 {
                    changed.push((a, b, lost, extra, left, right));
                } else if !left.is_empty() {
                    unchanged.push((a, b, left));
                }
                missing += lost;
                excess += extra;
            }
        }
        let area = d.pitch * d.pitch;
        let report = serde_json::json!({
            "type":"result", "mode":mode, "axis":format!("{axis:?}"),
            "pitch_mm":d.pitch, "size":[width,height], "missing_mm3":missing*area,
            "excess_mm3":excess*area, "changed":changed, "unchanged":unchanged
        });
        println!("{report}");
    }
}

/// Retain all native step transitions and Fast move pieces. No visual resampling here.
#[test]
#[ignore = "emit transition data for the parity report"]
fn measure_motion_transitions() {
    use bench_ingest::BenchEventKind::{Duty, Move, PinLevel, Step};
    for (mode, file) in [("exact", "fw_face_pocket.sbrec.zst"), ("fast", "fast_face_pocket.sbrec.zst")] {
        let mut totals = [0i64; 3];
        let mut count = 0;
        for e in events(file) {
            let time = e.time.0;
            match e.kind {
                Step { actuator, positive } => {
                    let i = usize::from(actuator.0);
                    let delta = if positive { 1 } else { -1 };
                    totals[i] += delta;
                    println!("STEP {time} {i} {delta}");
                }
                Move(piece) => {
                    for (n, d) in totals.iter_mut().zip(piece.deltas) {
                        *n += i64::from(d);
                    }
                    println!(
                        "PIECE {time} {} {} {} {} {}",
                        piece.duration_us, piece.shape, piece.deltas[0], piece.deltas[1], piece.deltas[2]
                    );
                }
                PinLevel { pin, level } => println!("OUTPUT {mode} {time} pin {} {level}", pin.0),
                Duty { channel, duty, frequency_hz } => {
                    println!("OUTPUT {mode} {time} duty {} {duty} {frequency_hz}", channel.0)
                }
                _ => continue,
            }
            count += 1;
        }
        assert!(count > 0);
        assert_eq!(totals, [0; 3]);
    }
}
