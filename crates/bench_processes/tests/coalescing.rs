//! Segment coalescing (spec 11): in Optimized resolution mode the dispatcher merges runs of collinear cutting
//! segments into one sweep. The removed volume and the workpiece checksum match the uncoalesced run; Full mode,
//! an active probe and a precision window never merge; the probe sees the same stock either way.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::warnings::MILL_REPORTS_BATCHED;
use bench_processes::{Dispatcher, MillParams, MillProcess, ToolLibrary};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

const STEP: f64 = 0.1;

/// `fine`: the stock is created in Full mode (every cell at level 0, as under a tool the resolution manager
/// refines) and then switched to `mode`; otherwise it is created in `mode` (Optimized: coarse background).
fn stock(mode: ResolutionMode, max_run: u16, fine: bool) -> TriDexelWorkpiece {
    let aluminium = MaterialTable::builtin().by_name("aluminum_6061").expect("built-in material").id;
    let mut config = WorkpieceConfig::new(
        "coalescing",
        DVec3::ZERO,
        DVec3::new(30.0, 20.0, 10.0),
        0.1,
        InitialShape::Block { material: aluminium },
    );
    config.resolution_mode = if fine { ResolutionMode::Full } else { mode };
    config.optimized_coalesce_max_segments = max_run;
    let mut wp = TriDexelWorkpiece::create(config, 1).expect("workpiece");
    wp.set_mode(mode, SimTime(0)).expect("mode");
    wp
}

fn dispatcher() -> Dispatcher {
    let mut d = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    d.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    d
}

fn pose(translation: DVec3) -> Isometry3 {
    Isometry3 { rotation: DQuat::IDENTITY, translation }
}

/// Back and forth rows of 0.1 mm segments at depth, 3 mm apart (a small pocket).
fn pocket() -> Vec<ToolMotionSegment> {
    let (length, rows, steps) = (20.0, 4_u32, 200_u32);
    let mut out = Vec::new();
    for row in 0..rows {
        let y = 5.0 + f64::from(row) * 3.0;
        for step in 0..steps {
            let x = |k: u32| {
                let along = f64::from(k) * STEP;
                5.0 + if row % 2 == 0 { along } else { length - along }
            };
            let (from, to) = (DVec3::new(x(step), y, 8.0), DVec3::new(x(step + 1), y, 8.0));
            let id = u64::try_from(out.len()).unwrap_or(0) + 1;
            out.push(ToolMotionSegment {
                id,
                t0: SimTime(id * 10_000),
                t1: SimTime((id + 1) * 10_000),
                from: pose(from),
                to: pose(to),
                from_machine: pose(from),
                to_machine: pose(to),
                kind: SegmentKind::Feed,
                tool: Some(ToolId::new("endmill_6mm_2f")),
                assembly_id: None,
                spindle_rpm: 12_000.0,
                spindle_target_rpm: 12_000.0,
                spindle_turns: [0.0; 2],
                spindle_command_time: SimTime(0),
                spindle_counterclockwise: false,
                extruder_rate_mm_s: none(),
                laser_power: 0.0,
                pen_down: None,
                extruder_delta_mm: none(),
                hotend_c: none(),
                bed_c: None,
                max_deviation_mm: 0.0,
            });
        }
    }
    out
}

struct Outcome {
    removed: f64,
    checksum: u64,
    reports: usize,
    merged_segments: u64,
    batched_note: bool,
    wp: TriDexelWorkpiece,
}

fn run(mode: ResolutionMode, max_run: u16, probe_active: bool, fine: bool) -> Outcome {
    let mut wp = stock(mode, max_run, fine);
    let mut d = dispatcher();
    let (mut removed, mut reports, mut batched_note) = (0.0, 0, false);
    for batch in pocket().chunks(128) {
        for result in d.on_segments(batch, Some(&mut wp), probe_active) {
            reports += result.reports.len();
            removed += result.reports.iter().map(|r| r.removed_volume_mm3).sum::<f64>();
            batched_note |= result.warnings.iter().any(|w| w.code == MILL_REPORTS_BATCHED);
        }
    }
    let merged_segments = d.coalescing_json()["merged_segments"].as_u64().unwrap_or(0);
    Outcome { removed, checksum: wp.checksum(), reports, merged_segments, batched_note, wp }
}

#[test]
fn optimized_coalescing_keeps_the_removed_volume_and_the_checksum() {
    let plain = run(ResolutionMode::Optimized, 0, false, true);
    let merged = run(ResolutionMode::Optimized, 8, false, true);
    assert_eq!(plain.reports, 800, "one report per segment without coalescing");
    assert_eq!(plain.merged_segments, 0);
    assert!(merged.merged_segments > 700, "most segments merge: {}", merged.merged_segments);
    assert!(merged.reports < plain.reports / 4, "reports are batched: {} of {}", merged.reports, plain.reports);
    assert!((merged.removed - plain.removed).abs() < 1e-9 * plain.removed.max(1.0), "{merged:?} {plain:?}",
        merged = merged.removed, plain = plain.removed);
    assert_eq!(merged.checksum, plain.checksum, "the same workpiece");
    assert!(merged.batched_note, "{MILL_REPORTS_BATCHED} tells that reports are batched");
    assert!(!plain.batched_note);
}

#[test]
fn coarse_background_coalescing_keeps_the_checksum_too() {
    let plain = run(ResolutionMode::Optimized, 0, false, false);
    let merged = run(ResolutionMode::Optimized, 8, false, false);
    assert_eq!(merged.merged_segments, 800);
    assert_eq!(merged.checksum, plain.checksum);
    assert!((merged.removed - plain.removed).abs() < 1e-9 * plain.removed.max(1.0));
}

#[test]
fn full_mode_never_coalesces() {
    let full = run(ResolutionMode::Full, 8, false, true);
    assert_eq!(full.merged_segments, 0);
    assert_eq!(full.reports, 800, "one report per segment");
    assert!(!full.batched_note);
    let off = run(ResolutionMode::Full, 0, false, true);
    assert_eq!(full.checksum, off.checksum);
}

#[test]
fn an_active_probe_stops_coalescing() {
    let probing = run(ResolutionMode::Optimized, 8, true, true);
    assert_eq!(probing.merged_segments, 0);
    assert_eq!(probing.reports, 800);
    let plain = run(ResolutionMode::Optimized, 0, false, true);
    assert_eq!(probing.checksum, plain.checksum);
}

#[test]
fn a_probe_touches_the_same_stock_either_way() {
    let merged = run(ResolutionMode::Optimized, 8, false, true);
    let plain = run(ResolutionMode::Optimized, 0, false, true);
    // Straight down onto the pocket floor, and sideways into a pocket wall.
    for (start, end) in [
        (DVec3::new(10.0, 5.0, 9.5), DVec3::new(10.0, 5.0, 4.0)),
        (DVec3::new(10.0, 1.0, 7.0), DVec3::new(10.0, 6.0, 7.0)),
    ] {
        let a = merged.wp.sweep_ball(start, end, 0.5, 1e-4, |_| true).expect("probe");
        let b = plain.wp.sweep_ball(start, end, 0.5, 1e-4, |_| true).expect("probe");
        assert!(a.is_some(), "the probe touches the part");
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }
}

#[test]
fn an_open_precision_window_stops_coalescing() {
    use bench_workpiece::resolution::precision::PrecisionRequest;
    use bench_workpiece::types::Aabb;
    let mut wp = stock(ResolutionMode::Optimized, 8, true);
    let anchor = DVec3::new(10.0, 5.0, 8.0);
    let request = PrecisionRequest {
        anchor,
        bounds: Aabb { min: anchor - DVec3::splat(0.5), max: anchor + DVec3::splat(0.5) },
        level: -4,
        ray_limit: 1_000_000,
    };
    let job = wp.prepare_precision_window(request).expect("prepare").expect("a window is needed");
    let window = job.run(100_000_000).expect("window");
    wp.finish_precision_window(window, SimTime(0)).expect("commit");
    assert!(wp.precision_window().is_some());
    let mut d = dispatcher();
    // The first batch runs under the window (its own edits make the window stale, which the precision host
    // would replace; this test has no host).
    let first = pocket();
    let results = d.on_segments(&first[..128], Some(&mut wp), false);
    assert_eq!(d.coalescing_json()["merged_segments"], 0, "no merging while the probe window is open");
    assert_eq!(results.iter().map(|r| r.reports.len()).sum::<usize>(), 128, "one report per segment");
}

fn none<T: Default>() -> T {
    T::default()
}

/// The live path: one segment per call through `on_segments_held`, then a final flush.
fn run_live(max_run: u16, flush_every: Option<usize>) -> (Outcome, usize) {
    let mut wp = stock(ResolutionMode::Optimized, max_run, true);
    let mut d = dispatcher();
    let (mut removed, mut reports, mut flushes_with_held) = (0.0, 0, 0);
    let mut account = |result: bench_processes::SegmentResult| {
        reports += result.reports.len();
        removed += result.reports.iter().map(|r| r.removed_volume_mm3).sum::<f64>();
    };
    for (index, segment) in pocket().iter().enumerate() {
        for result in d.on_segments_held(std::slice::from_ref(segment), Some(&mut wp), false) {
            account(result);
        }
        if flush_every.is_some_and(|every| (index + 1) % every == 0) {
            flushes_with_held += usize::from(d.has_held());
            account(d.flush(&mut wp));
            assert!(!d.has_held());
        }
    }
    flushes_with_held += usize::from(d.has_held());
    account(d.flush(&mut wp));
    assert!(!d.has_held(), "flush leaves nothing held");
    let merged_segments = d.coalescing_json()["merged_segments"].as_u64().unwrap_or(0);
    let outcome = Outcome { removed, checksum: wp.checksum(), reports, merged_segments, batched_note: false, wp };
    (outcome, flushes_with_held)
}

#[test]
fn live_single_segment_calls_coalesce_and_match_the_uncoalesced_run() {
    let plain = run(ResolutionMode::Optimized, 0, false, true);
    let (live, _) = run_live(8, None);
    assert!(live.merged_segments > 700, "runs form across calls: {}", live.merged_segments);
    assert!(live.reports < plain.reports / 4, "{} of {}", live.reports, plain.reports);
    assert!((live.removed - plain.removed).abs() < 1e-9 * plain.removed.max(1.0));
    assert_eq!(live.checksum, plain.checksum);
    assert!(live.wp.op_log().len() < plain.wp.op_log().len(), "fewer edits in the log");
}

#[test]
fn live_flushes_at_arbitrary_points_keep_the_result_identical() {
    let plain = run(ResolutionMode::Optimized, 0, false, true);
    for every in [1, 3, 7, 50, 199, 200, 201] {
        let (live, held) = run_live(8, Some(every));
        assert_eq!(live.checksum, plain.checksum, "flush every {every}");
        assert!((live.removed - plain.removed).abs() < 1e-9 * plain.removed.max(1.0), "flush every {every}");
        assert!(every == 1 || held > 0, "something was held at some flush ({every})");
    }
}

#[test]
fn live_mode_without_a_flush_holds_the_last_run_and_probe_or_full_mode_flush_it() {
    let segments = pocket();
    let mut wp = stock(ResolutionMode::Optimized, 8, true);
    let mut d = dispatcher();
    for segment in &segments[..3] {
        d.on_segments_held(std::slice::from_ref(segment), Some(&mut wp), false);
    }
    assert!(d.has_held());
    assert!(d.save_state().is_none(), "a held run is not checkpointable");
    let before = wp.checksum();
    // A probe becoming active applies the held run at the next call.
    let reports: usize =
        d.on_segments_held(&segments[3..4], Some(&mut wp), true).iter().map(|r| r.reports.len()).sum();
    assert!(!d.has_held());
    assert!(reports >= 2, "the held run and the new segment both reported: {reports}");
    assert_ne!(wp.checksum(), before);
    let mut plain = stock(ResolutionMode::Optimized, 0, true);
    let mut p = dispatcher();
    for segment in &segments[..4] {
        p.on_segments(std::slice::from_ref(segment), Some(&mut plain), false);
    }
    assert_eq!(wp.checksum(), plain.checksum());
    assert!(d.save_state().is_some());
}

#[test]
fn live_direction_change_flushes_the_run() {
    let segments = pocket();
    let mut wp = stock(ResolutionMode::Optimized, 8, true);
    let mut d = dispatcher();
    // 200 segments of row 0, then the first of row 1 (a different direction and line).
    for segment in &segments[..201] {
        d.on_segments_held(std::slice::from_ref(segment), Some(&mut wp), false);
    }
    let mut plain = stock(ResolutionMode::Optimized, 0, true);
    let mut p = dispatcher();
    for segment in &segments[..200] {
        p.on_segments(std::slice::from_ref(segment), Some(&mut plain), false);
    }
    // Only the open run of row 1 (one segment) may still be held.
    assert!(d.has_held());
    assert_eq!(wp.checksum(), plain.checksum(), "row 0 is fully in the workpiece");
    d.on_reset();
    assert!(!d.has_held(), "a reset drops the held run");
}
