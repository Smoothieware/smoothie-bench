//! Workpiece benchmarks for the spec 11 gates (PG1, PG2, PG3, PG7, PG8, PG13). A plain harness (no criterion):
//! each bench prints one JSONL line `{"type":"result","bench":..,"value":..,"unit":..,"gate":..,"pass":..}`
//! and the process exits 1 when a gate fails. `BENCH_QUICK=1` shortens the replay. Spec 11 11.7: the 1-minute
//! load average is recorded at start, and on a busy host (load above half the cores) the benches still run and
//! print their values but produce no gate result (`"pass":null`, `"gated":false`) and never fail.
#![allow(missing_docs)]
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, ResolutionMode, StampSweep, SweepPath, WorkpieceConfig};
use bench_workpiece::shm::contour::contour_surface;
use bench_workpiece::shm::record::{encode_record, RecordGeometry};
use bench_workpiece::shm::store_writer::{StoreWriter, TileUpdate};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::Pose;
use bench_workpiece::tile::TileView;
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::time::Instant;

fn block(size: DVec3, pitch: f64, mode: ResolutionMode) -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "bench",
        DVec3::ZERO,
        size,
        pitch,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = mode;
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn cut(body: &StampBody, a: DVec3, b: DVec3, pitch: f64) -> EditOp {
    let path =
        SweepPath { start: Pose::new(a, DVec3::Z), end: Pose::new(b, DVec3::Z), max_substep_mm: pitch / 2.0 };
    EditOp::Subtract { sweep: StampSweep { body: body.clone(), path, tag: TagId(0) } }
}

/// Whether this host is quiet enough for gate results (spec 11 11.7), from `/proc/loadavg` and the host's
/// logical processors in `/proc/cpuinfo`; printed as an info line. Unknown values count as busy.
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

/// Prints one result; a gate result (and a failure) only on a quiet host.
fn report(
    bench: &str,
    value: f64,
    unit: &str,
    gate: f64,
    lower_is_better: bool,
    quiet: bool,
    failed: &mut bool,
) {
    if !quiet {
        println!(
            r#"{{"type":"result","bench":"{bench}","value":{value:.3},"unit":"{unit}","gate":{gate},"pass":null,"gated":false,"reason":"host load above half the cores"}}"#
        );
        return;
    }
    let pass = if lower_is_better { value <= gate } else { value >= gate };
    *failed |= !pass;
    println!(
        r#"{{"type":"result","bench":"{bench}","value":{value:.3},"unit":"{unit}","gate":{gate},"pass":{pass},"gated":true}}"#
    );
}

fn main() {
    let mut failed = false;
    let quiet = host_is_quiet();
    let pitch = 0.1;
    let source = ChangeSource::Process("mill".into());

    // PG1 (spec 11, Optimized mode since M3b): a 300 x 300 x 50 mm block at 0.1 mm is created in under 5 ms
    // and holds under 1 MB. Time is the median of 9 creations (load gated); memory is deterministic and always
    // gated.
    let mut times = Vec::new();
    let mut bytes = 0;
    for _ in 0..9 {
        let start = Instant::now();
        let wp = block(DVec3::new(300.0, 300.0, 50.0), pitch, ResolutionMode::Optimized);
        times.push(start.elapsed().as_secs_f64() * 1e3);
        bytes = wp.stats().memory_bytes;
    }
    times.sort_by(f64::total_cmp);
    report("create_block_ms", times[times.len() / 2], "ms", 5.0, true, quiet, &mut failed);
    report("create_block_memory", bytes as f64 / 1e6, "MB", 1.0, true, true, &mut failed);

    // PG2: one stamp of a 6 mm flat end mill 2 mm deep, single thread.
    let tool = StampBody::revolved(ToolProfile::flat(6.0, 20.0, 6.0, 50.0));
    if let Ok(rounds) = std::env::var("BENCH_PROFILE_PG2") {
        // Profiling only (not a gate): repeats the PG2 stamps on fresh blocks for a sampling profiler.
        profile_pg2(&tool, rounds.parse().unwrap_or(200), &source);
        return;
    }
    let mut wp = block(DVec3::new(40.0, 40.0, 20.0), pitch, ResolutionMode::Full);
    wp.set_threads(1).expect("pool");
    let mut samples = Vec::new();
    for i in 0..40 {
        let x = 5.0 + f64::from(i) * 0.75;
        let tip = DVec3::new(x, 20.0, 18.0);
        let start = Instant::now();
        wp.apply(&cut(&tool, tip, tip, pitch), SimTime(0), &source).expect("stamp");
        samples.push(start.elapsed().as_secs_f64() * 1e6);
    }
    samples.sort_by(f64::total_cmp);
    report("stamp_flat_median", samples[samples.len() / 2], "us", 400.0, true, quiet, &mut failed);
    stamp_breakdown(&tool, &mut wp, &source);

    // PG3: a pocket job at 25 mm/s on 4 threads: wall time at most half the job's simulated time.
    let quick = std::env::var("BENCH_QUICK").is_ok();
    let side = if quick { 30.0 } else { 100.0 };
    let mut wp = block(DVec3::new(side + 20.0, side + 20.0, 30.0), pitch, ResolutionMode::Full);
    wp.set_threads(4).expect("pool");
    let mut ops = Vec::new();
    let mut length = 0.0;
    for depth in [28.0, 26.0] {
        let mut y = 13.0;
        let mut forward = true;
        while y <= side + 7.0 {
            let (x0, x1) = if forward { (13.0, side + 7.0) } else { (side + 7.0, 13.0) };
            ops.push(cut(&tool, DVec3::new(x0, y, depth), DVec3::new(x1, y, depth), pitch));
            length += side - 6.0;
            if y + 3.0 <= side + 7.0 {
                ops.push(cut(&tool, DVec3::new(x1, y, depth), DVec3::new(x1, y + 3.0, depth), pitch));
                length += 3.0;
            }
            y += 3.0;
            forward = !forward;
        }
    }
    let sim_seconds = length / 25.0;
    let start = Instant::now();
    for op in &ops {
        wp.apply(op, SimTime(0), &source).expect("cut");
    }
    let wall = start.elapsed().as_secs_f64();
    report("replay_mill_wall_over_sim", wall / sim_seconds, "ratio", 0.5, true, quiet, &mut failed);

    // PG7: SBTL record encode per 32 x 32 tile.
    let tiles: Vec<_> = wp.tiles().map(|(id, t)| (*id, t.clone())).collect();
    let mut out = Vec::new();
    let start = Instant::now();
    for (id, tile) in &tiles {
        out.clear();
        encode_record(tile.as_ref() as &dyn TileView, &RecordGeometry::of(wp.dims(), *id), 1, &mut out);
    }
    report(
        "record_encode",
        start.elapsed().as_secs_f64() * 1e6 / tiles.len() as f64,
        "us",
        50.0,
        true,
        quiet,
        &mut failed,
    );

    // PG8: one 32 by 32 node surface patch with its boundary and a stepped cut.
    let sample_size = DVec3::new(31.0, 31.0, 8.0) * pitch;
    let mut sample = block(sample_size, pitch, ResolutionMode::Full);
    sample
        .apply(
            &EditOp::SubtractBox {
                min: DVec3::new(11.0, 9.0, 5.0) * pitch,
                max: DVec3::new(23.0, 24.0, 9.0) * pitch,
            },
            SimTime::ZERO,
            &source,
        )
        .expect("mesh sample");
    let views: Vec<&dyn TileView> = sample.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    let mut mesh_times: Vec<_> = (0..30)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(contour_surface(&views, sample.dims(), 0, 1));
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    mesh_times.sort_by(f64::total_cmp);
    report("tile_mesh", mesh_times[mesh_times.len() / 2], "us", 1500.0, true, quiet, &mut failed);

    // PG13: store publish of dense records.
    let updates: Vec<TileUpdate> = tiles
        .iter()
        .map(|(id, tile)| {
            let mut bytes = Vec::new();
            encode_record(tile.as_ref() as &dyn TileView, &RecordGeometry::of(wp.dims(), *id), 1, &mut bytes);
            TileUpdate { id: *id, version: tile.version, record: Some(bytes) }
        })
        .collect();
    let mut writer = StoreWriter::create(1, 1, 64 << 20).expect("store");
    let rounds = 5;
    let start = Instant::now();
    for _ in 0..rounds {
        writer.publish(&updates, 1).expect("publish");
    }
    let per_second = (updates.len() * rounds) as f64 / start.elapsed().as_secs_f64();
    report("store_publish", per_second, "records/s", 10_000.0, false, quiet, &mut failed);

    std::process::exit(i32::from(failed));
}

/// `BENCH_PROFILE_PG2=N`: the PG2 stamp sequence on `N` fresh blocks, for a sampling profiler.
fn profile_pg2(tool: &StampBody, rounds: u32, source: &ChangeSource) {
    let pitch = 0.1;
    let mut total = 0.0;
    for _ in 0..rounds {
        let mut wp = block(DVec3::new(40.0, 40.0, 20.0), pitch, ResolutionMode::Full);
        wp.set_threads(1).expect("pool");
        let start = Instant::now();
        for i in 0..40 {
            let tip = DVec3::new(5.0 + f64::from(i) * 0.75, 20.0, 18.0);
            wp.apply(&cut(tool, tip, tip, pitch), SimTime(0), source).expect("stamp");
        }
        total += start.elapsed().as_secs_f64() * 1e6;
    }
    println!(
        r#"{{"type":"info","bench":"profile_pg2_mean_us","us":{:.3}}}"#,
        total / f64::from(rounds) / 40.0
    );
}

/// PG2 breakdown (info lines): the same stamps again (every ray already cut, so ray math without writes) and
/// the ray math alone over the three ray sets of one stamp.
fn stamp_breakdown(tool: &StampBody, wp: &mut TriDexelWorkpiece, source: &ChangeSource) {
    use bench_workpiece::engine::ray_edit::LayerRay;
    use bench_workpiece::stamp::{PreparedBody, Ranges};
    use bench_workpiece::Axis;
    let pitch = wp.dims().pitch;
    let mut again = Vec::new();
    for i in 0..40 {
        let tip = DVec3::new(5.0 + f64::from(i) * 0.75, 20.0, 18.0);
        let start = Instant::now();
        wp.apply(&cut(tool, tip, tip, pitch), SimTime(0), source).expect("stamp");
        again.push(start.elapsed().as_secs_f64() * 1e6);
    }
    again.sort_by(f64::total_cmp);
    println!(r#"{{"type":"info","bench":"stamp_flat_repeat_median","us":{:.3}}}"#, again[again.len() / 2]);
    let dims = *wp.dims();
    let pose = Pose::new(DVec3::new(20.0, 20.0, 18.0), DVec3::Z).body();
    let prepared = PreparedBody::new(tool, &pose, true);
    let bbox = tool.world_aabb(&pose, true);
    let mut ranges = Ranges::new();
    let mut rays = 0u64;
    let start = Instant::now();
    for axis in Axis::ALL {
        let (pa, pb) = axis.plane_axes();
        let Some(rect) = dims.rays_in_rect(
            axis,
            0,
            (pa.coord(bbox.min), pb.coord(bbox.min)),
            (pa.coord(bbox.max), pb.coord(bbox.max)),
        ) else {
            continue;
        };
        let w = dims.layer_of(axis, axis.coord(pose.tip) - dims.origin_along(axis));
        for b in rect.b0..=rect.b1 {
            for a in rect.a0..=rect.a1 {
                let ray = LayerRay::new(&dims, axis, 0, a, b, w);
                prepared.ray_ranges(&ray.ray_ref(), ray.q, &mut ranges);
                std::hint::black_box(&ranges);
                rays += 1;
            }
        }
    }
    let us = start.elapsed().as_secs_f64() * 1e6;
    println!(r#"{{"type":"info","bench":"stamp_ray_math","rays":{rays},"us":{us:.3}}}"#);
}
