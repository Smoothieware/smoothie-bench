//! Adaptive-resolution benchmarks for the spec 11 gates PG20 (refine a 32 x 32 tile from level 1 to 0), PG21
//! (plan 100,000 cells) and PG22 (handle one view hint), plan 12 AR-28. Same output and load rule as the
//! `workpiece` bench: one JSONL result line per bench, gate results only on a quiet host, exit 1 on a failure.
//! The other AR-28 benches (`refine_cell_l2_l0`, `coarsen_cell`, `oracle_rays_per_s`, `cell_index_add`,
//! `oplog_append`) have no gate and print `info` lines.
#![allow(missing_docs)]
use bench_types::resolution::{
    InterestSource, Region, ResolutionMode, ResolutionPolicy, ViewCamera, ViewHint, ViewportPx,
};
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, StampSweep, SweepPath, WorkpieceConfig};
use bench_workpiece::resolution::budget::CellInfo;
use bench_workpiece::resolution::geometry::tiles_of_cell;
use bench_workpiece::resolution::interest::{InterestRegistry, VIEW_TTL_MS};
use bench_workpiece::resolution::op_log::{OpLog, OpLogConfig};
use bench_workpiece::resolution::planner::{plan_timed, CellGrid, PlannerInput};
use bench_workpiece::resolution::tile_index::CellIndex;
use bench_workpiece::resolution::view::ViewState;
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::Pose;
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{Axis, CellId, MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

#[allow(clippy::cast_precision_loss)]
fn host_is_quiet() -> bool {
    let load = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|text| text.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()));
    let cores = std::fs::read_to_string("/proc/cpuinfo")
        .map_or(0, |text| text.lines().filter(|l| l.starts_with("processor")).count());
    let quiet = load.is_some_and(|load| cores > 0 && load <= cores as f64 / 2.0);
    let load = load.map_or_else(|| "null".to_owned(), |l| format!("{l:.2}"));
    println!(r#"{{"type":"info","bench":"host","load1":{load},"cores":{cores},"quiet":{quiet}}}"#);
    quiet
}

fn report(bench: &str, value: f64, unit: &str, gate: f64, quiet: bool, failed: &mut bool) {
    if !quiet {
        println!(
            r#"{{"type":"result","bench":"{bench}","value":{value:.4},"unit":"{unit}","gate":{gate},"pass":null,"gated":false,"reason":"host load above half the cores"}}"#
        );
        return;
    }
    let pass = value <= gate;
    *failed |= !pass;
    println!(
        r#"{{"type":"result","bench":"{bench}","value":{value:.4},"unit":"{unit}","gate":{gate},"pass":{pass},"gated":true}}"#
    );
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn cut(body: &StampBody, a: DVec3, b: DVec3, pitch: f64) -> EditOp {
    let path =
        SweepPath { start: Pose::new(a, DVec3::Z), end: Pose::new(b, DVec3::Z), max_substep_mm: pitch / 2.0 };
    EditOp::Subtract { sweep: StampSweep { body: body.clone(), path, tag: TagId(0) } }
}

/// A 25.6 mm cube (one cell at 0.1 mm) at `level` with a typical history: a facing pass and a slot.
fn milled_cell(pitch: f64, level: i8) -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "pg20",
        DVec3::ZERO,
        DVec3::splat(25.6),
        pitch,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = level;
    let mut wp = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    let source = ChangeSource::Process("mill".into());
    let face = StampBody::revolved(ToolProfile::flat(10.0, 20.0, 10.0, 50.0));
    let slot = StampBody::revolved(ToolProfile::flat(6.0, 20.0, 6.0, 50.0));
    for (body, a, b) in [
        (&face, DVec3::new(-6.0, 4.0, 24.6), DVec3::new(32.0, 4.0, 24.6)),
        (&face, DVec3::new(-6.0, 12.0, 24.6), DVec3::new(32.0, 12.0, 24.6)),
        (&face, DVec3::new(-6.0, 20.0, 24.6), DVec3::new(32.0, 20.0, 24.6)),
        (&slot, DVec3::new(5.0, 12.8, 21.0), DVec3::new(20.0, 12.8, 21.0)),
    ] {
        wp.apply(&cut(body, a, b, pitch), SimTime(0), &source).expect("cut");
    }
    wp
}

fn main() {
    let mut failed = false;
    let quiet = host_is_quiet();
    let pitch = 0.1;
    let cell = CellId { x: 0, y: 0, z: 0 };

    // PG20: refine one milled cell from level 1 to 0; the figure is per 32 x 32 level-0 tile produced.
    let mut per_tile = Vec::new();
    for _ in 0..5 {
        let mut wp = milled_cell(pitch, 1);
        assert_eq!(wp.level_of(cell), 1, "the bench cell starts at level 1");
        let tiles = tiles_of_cell(wp.dims(), cell, 0).len().max(1);
        let job = wp.prepare_level_change(cell, 0).expect("prepare").expect("a level change");
        let start = Instant::now();
        let result = job.run().expect("refine");
        let elapsed = start.elapsed().as_secs_f64() * 1e3;
        wp.finish_level_change(result, SimTime(0)).expect("finish");
        #[allow(clippy::cast_precision_loss)]
        per_tile.push(elapsed / tiles as f64);
    }
    report("refine_cell_l1_l0_per_tile_ms", median(per_tile), "ms", 2.0, quiet, &mut failed);

    // PG21: plan 100,000 cells (50 x 50 x 40) with a view, a tool tip and a pin.
    let grid = CellGrid { origin: DVec3::ZERO, cell_edge_mm: 25.6, counts: [50, 50, 40] };
    let cells = vec![
        CellInfo {
            level: 4,
            dense_fraction: 0.2,
            intervals_per_ray: 1.2,
            inside: 1.0,
            ..CellInfo::default()
        };
        grid.len()
    ];
    let policy = ResolutionPolicy { memory_budget_mb: 2048, ..ResolutionPolicy::default() };
    let mut registry = InterestRegistry::new();
    let camera = ViewCamera::Perspective {
        position: [640.0, -400.0, 900.0],
        target: [640.0, 640.0, 0.0],
        up: [0.0, 0.0, 1.0],
        fov_y_deg: 45.0,
    };
    let viewport = ViewportPx { width: 1600, height: 900 };
    registry.upsert(
        InterestSource::ViewCamera("bench".into()),
        Region::Frustum { camera: camera.clone(), viewport_px: viewport },
        0,
        3,
        Some(VIEW_TTL_MS),
        0,
    );
    registry.upsert(
        InterestSource::ToolTip("tool".into()),
        Region::Aabb { min: [600.0, 600.0, 0.0], max: [620.0, 620.0, 30.0] },
        0,
        5,
        None,
        0,
    );
    let interests = registry.snapshot();
    let mut times = Vec::new();
    let mut phases = Vec::new();
    for _ in 0..9 {
        let input = PlannerInput {
            now_ms: 10_000,
            policy: &policy,
            grid: &grid,
            cells: &cells,
            interests: &interests,
            other_bytes: 0,
        };
        let start = Instant::now();
        let (out, phase) = plan_timed(black_box(&input));
        times.push(start.elapsed().as_secs_f64() * 1e3);
        black_box(out);
        phases.push(phase);
    }
    phases.sort_by(|a, b| a.iter().sum::<f64>().total_cmp(&b.iter().sum::<f64>()));
    let p = phases[phases.len() / 2];
    println!(
        r#"{{"type":"info","bench":"plan_100k_phases_ms","gather":{:.3},"settle":{:.3},"balance":{:.3},"budget":{:.3},"orders":{:.3}}}"#,
        p[0], p[1], p[2], p[3], p[4]
    );
    report("plan_100k_ms", median(times), "ms", 5.0, quiet, &mut failed);

    // PG22: handle one view hint: validate, derive the view, update the interest (the host's hint path).
    let mut times = Vec::new();
    for seq in 0..1000_u64 {
        let hint = ViewHint {
            client_id: "bench".into(),
            camera: camera.clone(),
            viewport_px: viewport,
            frame: "part".into(),
            focus_point: None,
            seq,
        };
        let start = Instant::now();
        hint.check().expect("valid hint");
        black_box(ViewState::new(&hint.camera, hint.viewport_px).expect("view"));
        registry.upsert(
            InterestSource::ViewCamera(hint.client_id.clone()),
            Region::Frustum { camera: hint.camera.clone(), viewport_px: hint.viewport_px },
            0,
            3,
            Some(VIEW_TTL_MS),
            seq,
        );
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    report("view_hint_handle_ms", median(times), "ms", 1.0, quiet, &mut failed);

    ungated(pitch, cell);
    if failed {
        std::process::exit(1);
    }
}

fn info(bench: &str, value: f64, unit: &str) {
    println!(r#"{{"type":"info","bench":"{bench}","value":{value:.4},"unit":"{unit}","gated":false}}"#);
}

/// Times one level change of `cell` to `to`, ms per level-`to` tile.
#[allow(clippy::cast_precision_loss)]
fn level_change_ms(wp: &mut TriDexelWorkpiece, cell: CellId, to: i8) -> f64 {
    let tiles = tiles_of_cell(wp.dims(), cell, to).len().max(1);
    let job = wp.prepare_level_change(cell, to).expect("prepare").expect("a level change");
    let start = Instant::now();
    let result = job.run().expect("level change");
    let elapsed = start.elapsed().as_secs_f64() * 1e3;
    wp.finish_level_change(result, SimTime(0)).expect("finish");
    elapsed / tiles as f64
}

/// The AR-28 benches without a spec 11 gate (informational).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn ungated(pitch: f64, cell: CellId) {
    const N: u64 = 100_000;
    let (mut l2, mut coarsen) = (Vec::new(), Vec::new());
    for _ in 0..5 {
        let mut wp = milled_cell(pitch, 2);
        l2.push(level_change_ms(&mut wp, cell, 0));
        coarsen.push(level_change_ms(&mut wp, cell, 3));
    }
    info("refine_cell_l2_l0_per_tile_ms", median(l2), "ms");
    // PG20 context: the same history applied directly at level 0 (what a refinement replays), per level-0 tile.
    let mut direct = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let wp = milled_cell(pitch, 0);
        let tiles = tiles_of_cell(wp.dims(), cell, 0).len().max(1);
        direct.push(start.elapsed().as_secs_f64() * 1e3 / tiles as f64);
    }
    info("edit_history_at_l0_per_tile_ms", median(direct), "ms");
    info("coarsen_cell_l0_l3_per_tile_ms", median(coarsen), "ms");

    let wp = milled_cell(pitch, 1);
    let last = wp.op_log().len();
    let start = Instant::now();
    let mut rays = 0_u32;
    for a in (0..256).step_by(4) {
        for b in (0..256).step_by(4) {
            black_box(wp.evaluate_ray(Axis::Z, a, b, 0, last));
            rays += 1;
        }
    }
    info("oracle_rays_per_s", f64::from(rays) / start.elapsed().as_secs_f64(), "rays/s");

    let mut index = CellIndex::new();
    let cells = [cell, CellId { x: 1, y: 0, z: 0 }];
    let start = Instant::now();
    for i in 0..N {
        index.add(i, Some(&cells[..=((i % 2) as usize)]));
    }
    info("cell_index_add_us", start.elapsed().as_secs_f64() * 1e6 / N as f64, "us");
    black_box(index.entries());

    let body = StampBody::revolved(ToolProfile::flat(6.0, 20.0, 6.0, 50.0));
    let op = Arc::new(cut(&body, DVec3::new(0.0, 0.0, 20.0), DVec3::new(10.0, 0.0, 20.0), pitch));
    let mut log = OpLog::new("bench", OpLogConfig::default());
    let start = Instant::now();
    for i in 0..N {
        log.append(Arc::clone(&op), None, i).expect("append");
    }
    info("oplog_append_us", start.elapsed().as_secs_f64() * 1e6 / N as f64, "us");
    black_box(log.len());
}
