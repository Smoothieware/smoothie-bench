//! The simulator's resolution manager (plan 12 AR-19): the tool tip and a close view refine their cells to
//! level 0 while far cells stay coarse, Full mode makes every cell level 0, pins hold a level, a tiny budget
//! raises `RES_BUDGET_EXCEEDED`, and every level change is logged as a typed event.
use bench_simulator::resolution_host::ResolutionHost;
use bench_types::resolution::{
    FlowStatus, PinRequest, ResolutionCommand, ResolutionMode, ResolutionPolicy, ResolutionPolicyPatch,
    ViewCamera, ViewHint, ViewportPx,
};
use bench_types::{LogEvent, RecordingLogger, SimTime};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::{CellId, MaterialId};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::time::Duration;

/// 60 x 60 x 20 mm at 0.1 mm: 3 x 3 x 1 cells of 25.6 mm, Optimized with background level 4.
fn stock() -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "stock",
        DVec3::ZERO,
        DVec3::new(60.0, 60.0, 20.0),
        0.1,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = 4;
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn policy() -> ResolutionPolicy {
    ResolutionPolicy { full_pitch_mm: 0.1, memory_budget_mb: 0, ..ResolutionPolicy::default() }
}

const fn cell(x: i32, y: i32) -> CellId {
    CellId { x, y, z: 0 }
}

/// Ticks every 100 ms of fake wall time until `done`; returns the last fake time. Fake time stands still while
/// jobs are in flight, so a slow host cannot let an interest expire before its cells are refined.
fn tick_until(
    host: &mut ResolutionHost,
    wp: &mut TriDexelWorkpiece,
    logger: &RecordingLogger,
    start_ms: u64,
    done: impl Fn(&TriDexelWorkpiece) -> bool,
) -> u64 {
    let mut now = start_ms;
    for _ in 0..5_000 {
        if host.in_flight() == 0 {
            now += 100;
        }
        let _ = host.tick(wp, now, SimTime(0), logger);
        if done(wp) && host.in_flight() == 0 {
            return now;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("levels did not settle: {:?}", wp.cell_levels().exceptions().collect::<Vec<_>>());
}

#[test]
fn the_tool_tip_refines_its_cell_and_far_cells_stay_coarse() {
    let logger = RecordingLogger::default();
    let mut wp = stock();
    let mut host = ResolutionHost::new(policy(), 2);
    host.attach(Some(&wp), policy());
    host.set_tool(&wp, DVec3::new(5.0, 5.0, 19.0), 3.0, DVec3::ZERO);
    tick_until(&mut host, &mut wp, &logger, 0, |w| w.level_of(cell(0, 0)) == 0);
    assert_eq!(wp.level_of(cell(0, 0)), 0);
    assert!(wp.level_of(cell(2, 2)) >= 2, "a far cell stays coarse: {}", wp.level_of(cell(2, 2)));
    let changes = logger
        .events()
        .into_iter()
        .filter(|(_, e)| matches!(e, LogEvent::ResolutionLevelChanged { to: 0, .. }))
        .count();
    assert!(changes >= 1, "level changes are logged as typed events");
    let stats = host.stats(&wp, "stock", FlowStatus::default(), Vec::new(), 0, 0);
    assert_eq!(stats.cell_counts, [3, 3, 1]);
    assert!(stats.level_histogram.get("0").copied().unwrap_or(0) >= 1);
}

#[test]
fn a_close_view_refines_and_full_mode_makes_every_cell_level_0() {
    let logger = RecordingLogger::default();
    let mut wp = stock();
    let mut host = ResolutionHost::new(policy(), 2);
    host.attach(Some(&wp), policy());
    let hint = ViewHint {
        client_id: "ui".into(),
        camera: ViewCamera::Perspective {
            position: [50.0, 50.0, 40.0],
            target: [50.0, 50.0, 20.0],
            up: [0.0, 1.0, 0.0],
            fov_y_deg: 45.0,
        },
        viewport_px: ViewportPx { width: 1600, height: 900 },
        frame: "part".into(),
        focus_point: None,
        seq: 1,
    };
    host.command(&ResolutionCommand::ViewHint { hint }, Some(&mut wp), 0, SimTime(0)).expect("hint");
    tick_until(&mut host, &mut wp, &logger, 0, |w| w.level_of(cell(1, 1)) <= 1);
    assert!(wp.level_of(cell(1, 1)) < 4, "the viewed cell refined");
    let full = ResolutionPolicyPatch { mode: Some(ResolutionMode::Full), ..ResolutionPolicyPatch::default() };
    host.command(&ResolutionCommand::SetPolicy { patch: full }, Some(&mut wp), 50_000, SimTime(0))
        .expect("full");
    let _ = host.tick(&mut wp, 60_000, SimTime(0), &logger);
    let levels = wp.cell_levels();
    assert!(levels.is_uniform() && levels.default_level() == 0, "Full: every cell at level 0");
}

#[test]
fn pins_hold_a_level_and_a_tiny_budget_is_reported() {
    let logger = RecordingLogger::default();
    let mut wp = stock();
    let tiny = ResolutionPolicy { memory_budget_mb: 1, ..policy() };
    let mut host = ResolutionHost::new(tiny.clone(), 2);
    host.attach(Some(&wp), tiny);
    let pin = PinRequest { min: [30.0, 30.0, 0.0], max: [50.0, 50.0, 20.0], level: 0 };
    host.command(
        &ResolutionCommand::Pin { pin_id: "keep".into(), request: pin },
        Some(&mut wp),
        0,
        SimTime(0),
    )
    .expect("pin");
    let mut warned = false;
    let mut now = 0;
    for _ in 0..200 {
        now += 100;
        let out = host.tick(&mut wp, now, SimTime(0), &logger);
        warned |= out.warnings.iter().any(|(code, _)| *code == "RES_BUDGET_EXCEEDED");
        if wp.level_of(cell(1, 1)) == 0 && host.in_flight() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(wp.level_of(cell(1, 1)), 0, "a pin is a correctness interest: the budget never coarsens it");
    assert!(warned, "a pinned level-0 cell (about 3 MB) does not fit 1 MB: RES_BUDGET_EXCEEDED");
    let stats = host.stats(&wp, "stock", FlowStatus::default(), Vec::new(), now, 0);
    assert!(stats.over_budget);
    assert_eq!(stats.pins.len(), 1);
    host.command(&ResolutionCommand::Unpin { pin_id: "keep".into() }, Some(&mut wp), now, SimTime(0))
        .expect("unpin");
    let missing =
        host.command(&ResolutionCommand::Unpin { pin_id: "keep".into() }, Some(&mut wp), now, SimTime(0));
    assert_eq!(missing.expect_err("second unpin").code, "resolution.pin_not_found");
}

#[test]
fn the_nozzle_refines_where_the_bead_lands_and_ahead_of_it() {
    // Plan 05 PR-21 / plan 12: an extruder nozzle is an interest source like a tool tip. At (50, 24) moving
    // +Y at 40 mm/s, the 250 ms lookahead reaches Y 34: cells (1, 0) and (1, 1) go to level 0.
    let logger = RecordingLogger::default();
    let mut wp = stock();
    let mut host = ResolutionHost::new(policy(), 2);
    host.attach(Some(&wp), policy());
    host.set_nozzle(&wp, "extruder", DVec3::new(50.0, 24.0, 19.5), 0.4, DVec3::new(0.0, 40.0, 0.0));
    tick_until(&mut host, &mut wp, &logger, 0, |w| {
        w.level_of(cell(1, 0)) == 0 && w.level_of(cell(1, 1)) == 0
    });
    assert!(wp.level_of(cell(0, 2)) >= 2, "a far cell stays coarse: {}", wp.level_of(cell(0, 2)));
    // The tool tip is a separate source (`tool_tip` kind, two sources); a nozzle outside the workpiece drops its
    // interest and leaves the tool's.
    let tool_tips = |host: &ResolutionHost, wp: &TriDexelWorkpiece| {
        host.stats(wp, "stock", FlowStatus::default(), Vec::new(), 0, 0).interests.get("tool_tip").copied()
    };
    host.set_tool(&wp, DVec3::new(5.0, 5.0, 19.0), 3.0, DVec3::ZERO);
    assert_eq!(tool_tips(&host, &wp), Some(2));
    host.set_nozzle(&wp, "extruder", DVec3::new(500.0, 500.0, 500.0), 0.4, DVec3::ZERO);
    assert_eq!(tool_tips(&host, &wp), Some(1));
}
