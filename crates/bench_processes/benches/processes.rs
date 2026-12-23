//! Process throughput (plan 05 PR-24): segments per second through the dispatcher and the real workpiece
//! engine, on synthetic segments. One JSON line per figure; times depend on the host, so they are reported
//! against the spec 11 milling target (20,000 segments/s at 0.1 mm) without failing the run.
#![allow(missing_docs)]
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::fdm::spool::SpoolModel;
use bench_processes::fdm::thermal_gate::ThermalGate;
use bench_processes::fdm::{ExtrusionParams, ExtrusionProcess};
use bench_processes::{Dispatcher, LaserParams, LaserProcess, MillParams, MillProcess, ToolLibrary};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};
use std::time::Instant;

const PITCH: f64 = 0.1;
const STEP: f64 = 0.1;
const SEGMENT_US: u64 = 10_000;

fn material(name: &str) -> bench_workpiece::types::MaterialId {
    MaterialTable::builtin().by_name(name).expect("built-in material").id
}

fn workpiece(size: [f64; 3], initial: InitialShape) -> TriDexelWorkpiece {
    let config = WorkpieceConfig::new("bench", DVec3::ZERO, DVec3::from_array(size), PITCH, initial);
    TriDexelWorkpiece::create(config, 8).expect("workpiece")
}

/// The pocket stock in `mode`, merging up to `max_run` segments per edit in Optimized mode. `fine`: created in
/// Full mode (every cell at level 0, as under a tool the resolution manager refines), then switched to `mode`;
/// otherwise created in `mode` (Optimized: coarse background cells, a cheap cut).
fn pocket_stock(mode: ResolutionMode, max_run: u16, fine: bool) -> TriDexelWorkpiece {
    let mut config = WorkpieceConfig::new(
        "bench",
        DVec3::ZERO,
        DVec3::new(50.0, 40.0, 10.0),
        PITCH,
        InitialShape::Block { material: material("aluminum_6061") },
    );
    config.resolution_mode = if fine { ResolutionMode::Full } else { mode };
    config.optimized_coalesce_max_segments = max_run;
    let mut wp = TriDexelWorkpiece::create(config, 8).expect("workpiece");
    wp.set_mode(mode, SimTime(0)).expect("mode");
    wp
}

/// `work` through `dispatcher` in batches of `chunk` segments (a batch is the unit of coalescing).
fn run_batched(
    name: &str,
    dispatcher: &mut Dispatcher,
    wp: &mut TriDexelWorkpiece,
    work: &[ToolMotionSegment],
    chunk: usize,
) {
    let before = wp.volume().total_mm3;
    let started = Instant::now();
    let mut warnings = 0;
    for batch in work.chunks(chunk) {
        for result in dispatcher.on_segments(batch, Some(&mut *wp), false) {
            warnings += result.warnings.len();
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    println!(
        r#"{{"type":"result","bench":"{name}","segments":{},"seconds":{seconds:.3},"segments_per_s":{:.0},"volume_change_mm3":{:.2},"warnings":{warnings},"coalescing":{}}}"#,
        work.len(),
        work.len() as f64 / seconds,
        wp.volume().total_mm3 - before,
        dispatcher.coalescing_json(),
    );
    println!(
        r#"{{"type":"checksum","bench":"{name}","volume_mm3":{:.6},"checksum":"{:016x}"}}"#,
        wp.volume().total_mm3,
        wp.checksum()
    );
}

/// The live path: one segment per call through `on_segments_held` (what the simulator does), one flush at the
/// end. Reports the same figures and checksum as [`run_batched`].
fn run_live(name: &str, dispatcher: &mut Dispatcher, wp: &mut TriDexelWorkpiece, work: &[ToolMotionSegment]) {
    let before = wp.volume().total_mm3;
    let started = Instant::now();
    let mut warnings = 0;
    for segment in work {
        for result in dispatcher.on_segments_held(std::slice::from_ref(segment), Some(&mut *wp), false) {
            warnings += result.warnings.len();
        }
    }
    warnings += dispatcher.flush(wp).warnings.len();
    let seconds = started.elapsed().as_secs_f64();
    println!(
        r#"{{"type":"result","bench":"{name}","segments":{},"seconds":{seconds:.3},"segments_per_s":{:.0},"volume_change_mm3":{:.2},"warnings":{warnings},"coalescing":{}}}"#,
        work.len(),
        work.len() as f64 / seconds,
        wp.volume().total_mm3 - before,
        dispatcher.coalescing_json(),
    );
    println!(
        r#"{{"type":"checksum","bench":"{name}","volume_mm3":{:.6},"checksum":"{:016x}"}}"#,
        wp.volume().total_mm3,
        wp.checksum()
    );
}

fn segment(id: u64, from: DVec3, to: DVec3, tool: Option<&str>) -> ToolMotionSegment {
    let at = |translation| Isometry3 { rotation: DQuat::IDENTITY, translation };
    ToolMotionSegment {
        id,
        t0: SimTime(id * SEGMENT_US),
        t1: SimTime((id + 1) * SEGMENT_US),
        from: at(from),
        to: at(to),
        from_machine: at(from),
        to_machine: at(to),
        kind: SegmentKind::Feed,
        tool: tool.map(ToolId::new),
        assembly_id: None,
        spindle_rpm: 0.0,
        spindle_target_rpm: 0.0,
        spindle_turns: [0.0; 2],
        spindle_command_time: SimTime(0),
        spindle_counterclockwise: false,
        extruder_rate_mm_s: empty(),
        laser_power: 0.0,
        pen_down: None,
        extruder_delta_mm: empty(),
        hotend_c: empty(),
        bed_c: None,
        max_deviation_mm: 0.0,
    }
}

/// Back and forth rows `length` long, `pitch` apart, cut into [`STEP`] segments.
fn raster(
    origin: DVec3,
    length: f64,
    rows: u32,
    row_pitch: f64,
    tool: Option<&str>,
) -> Vec<ToolMotionSegment> {
    let steps = (length / STEP).round() as u32;
    let mut out = Vec::new();
    for row in 0..rows {
        let y = origin.y + f64::from(row) * row_pitch;
        for step in 0..steps {
            let x = |k: u32| {
                let along = f64::from(k) * STEP;
                origin.x + if row % 2 == 0 { along } else { length - along }
            };
            let id = out.len() as u64 + 1;
            out.push(segment(
                id,
                DVec3::new(x(step), y, origin.z),
                DVec3::new(x(step + 1), y, origin.z),
                tool,
            ));
        }
    }
    out
}

/// On-CPU time of this process in seconds (Linux `/proc/self/stat`, 10 ms ticks), or 0 when unavailable.
/// Unlike wall-clock time it does not grow when other processes share the core, which makes before/after
/// comparisons on a busy host meaningful. Relative figures only: the spec 11 gate stays wall-clock on a quiet
/// host.
fn process_cpu_s() -> f64 {
    let Ok(text) = std::fs::read_to_string("/proc/self/stat") else { return 0.0 };
    // The fields after the parenthesised command name: state is field 3, utime 14 and stime 15.
    let Some(rest) = text.rsplit_once(')').map(|(_, rest)| rest) else { return 0.0 };
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ticks = |i: usize| fields.get(i).and_then(|f| f.parse::<f64>().ok()).unwrap_or(0.0);
    (ticks(11) + ticks(12)) / 100.0
}

fn run(
    name: &str,
    dispatcher: &mut Dispatcher,
    mut wp: Option<&mut TriDexelWorkpiece>,
    work: &[ToolMotionSegment],
) {
    let before = wp.as_ref().map(|w| w.volume().total_mm3);
    let started = Instant::now();
    let cpu_started = process_cpu_s();
    let mut warnings = 0;
    for s in work {
        warnings += dispatcher.on_segment(s, wp.as_deref_mut()).warnings.len();
    }
    let seconds = started.elapsed().as_secs_f64();
    let cpu_seconds = process_cpu_s() - cpu_started;
    let changed = match (before, wp) {
        (Some(before), Some(w)) => w.volume().total_mm3 - before,
        _ => 0.0,
    };
    println!(
        r#"{{"type":"result","bench":"{name}","segments":{},"seconds":{seconds:.3},"segments_per_s":{:.0},"cpu_seconds":{cpu_seconds:.3},"cpu_segments_per_s":{:.0},"volume_change_mm3":{changed:.2},"warnings":{warnings}}}"#,
        work.len(),
        work.len() as f64 / seconds,
        work.len() as f64 / cpu_seconds.max(1e-9),
    );
}

fn main() {
    // A 40 x 30 mm pocket, 2 mm deep, with the 6 mm end mill at half-diameter stepover.
    let mut wp = workpiece([50.0, 40.0, 10.0], InitialShape::Block { material: material("aluminum_6061") });
    let mut work = raster(DVec3::new(5.0, 5.0, 8.0), 40.0, 11, 3.0, Some("endmill_6mm_2f"));
    for s in &mut work {
        (s.spindle_rpm, s.spindle_target_rpm) = (12_000.0, 12_000.0);
    }
    let mut mill = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    mill.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    run("bench_mill_pocket", &mut mill, Some(&mut wp), &work);
    println!(r#"{{"type":"checksum","bench":"pocket","volume_mm3":{:.6},"checksum":"{:016x}"}}"#, wp.volume().total_mm3, wp.checksum());
    // The same pocket on one thread, to tell edit cost from pool overhead.
    let mut serial_wp =
        workpiece([50.0, 40.0, 10.0], InitialShape::Block { material: material("aluminum_6061") });
    serial_wp.set_threads(1).expect("serial");
    let mut serial = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    serial.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    run("bench_mill_pocket_serial", &mut serial, Some(&mut serial_wp), &work);
    println!(r#"{{"type":"checksum","bench":"pocket_serial","volume_mm3":{:.6},"checksum":"{:016x}"}}"#, serial_wp.volume().total_mm3, serial_wp.checksum());

    // `BENCH_POCKET_ONLY=1` stops after the two Full-mode pocket runs (repeatable before/after comparisons).
    if std::env::var_os("BENCH_POCKET_ONLY").is_some() {
        return;
    }

    // The same pocket in Optimized resolution: one edit per segment, then runs of up to 8 collinear segments
    // per edit (spec 11 section on coalescing); both keep the removed volume and the workpiece checksum.
    for (name, max_run, fine) in [
        ("bench_mill_pocket_optimized", 0, true),
        ("bench_mill_pocket_optimized_coalesced", 8, true),
        ("bench_mill_pocket_optimized_coarse", 0, false),
        ("bench_mill_pocket_optimized_coarse_coalesced", 8, false),
    ] {
        let mut wp = pocket_stock(ResolutionMode::Optimized, max_run, fine);
        let mut d = Dispatcher::default();
        let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
        d.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
        run_batched(name, &mut d, &mut wp, &work, 256);
    }

    // The live path (one segment per call, as the simulator hands them over): without and with coalescing.
    for (name, max_run, fine) in [
        ("bench_mill_pocket_live_optimized", 0, true),
        ("bench_mill_pocket_live_optimized_coalesced", 8, true),
        ("bench_mill_pocket_live_optimized_coarse", 0, false),
        ("bench_mill_pocket_live_optimized_coarse_coalesced", 8, false),
    ] {
        let mut wp = pocket_stock(ResolutionMode::Optimized, max_run, fine);
        let mut d = Dispatcher::default();
        let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
        d.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
        run_live(name, &mut d, &mut wp, &work);
    }

    // Ten solid layers of a 20 mm square.
    let mut wp = workpiece([30.0, 30.0, 5.0], InitialShape::Empty);
    let mut work = Vec::new();
    for layer in 0..10 {
        let z = 0.2 * f64::from(layer + 1);
        work.extend(raster(DVec3::new(5.0, 5.0, z), 20.0, 44, 0.45, Some("nozzle_0_4")));
    }
    for (index, s) in work.iter_mut().enumerate() {
        let id = index as u64 + 1;
        (s.id, s.t0, s.t1) = (id, SimTime(id * SEGMENT_US), SimTime((id + 1) * SEGMENT_US));
        s.extruder_delta_mm = vec![STEP * 0.033_857].into();
        s.extruder_rate_mm_s = vec![0.34_f32].into();
        s.hotend_c = vec![Some(205.0)].into();
        s.bed_c = Some(60.0);
    }
    let mut params = ExtrusionParams::new("extruder", 0, material("pla"));
    params.bed_min_c = Some(50.0);
    let mut fdm = Dispatcher::default();
    let spool = SpoolModel::new(330_000.0, 0.0, 1.75, "pla", 1.24);
    fdm.add(Box::new(ExtrusionProcess::new(params, ThermalGate::new(170.0, 190.0, 260.0), spool)));
    run("bench_fdm_cube", &mut fdm, Some(&mut wp), &work);

    // Forty engraved lines on plywood.
    let mut wp = workpiece([50.0, 40.0, 3.0], InitialShape::Block { material: material("plywood") });
    let mut work = raster(DVec3::new(5.0, 5.0, 8.0), 40.0, 40, 0.5, None);
    for s in &mut work {
        s.laser_power = 10.0;
    }
    let mut laser = Dispatcher::default();
    let params = LaserParams {
        peripheral_id: "laser".to_owned(),
        max_power_w: 10.0,
        spot_diameter_mm: 0.2,
        wavelength_nm: 450.0,
        focus_distance_mm: Some(5.0),
    };
    laser.add(Box::new(LaserProcess::new(params, MaterialTable::builtin())));
    run("bench_laser_cut", &mut laser, Some(&mut wp), &work);

    // Segments no process acts on.
    let empty: Vec<_> =
        (1..=200_000).map(|id| segment(id, DVec3::ZERO, DVec3::new(STEP, 0.0, 0.0), None)).collect();
    run("bench_dispatch_overhead", &mut mill, None, &empty);
}

fn empty<T: Default>() -> T {
    T::default()
}
