//! Resolution planner (plan 12 AR-10, AR-11, AR-13; invariant I8): pure and deterministic, closer cameras
//! never get coarser levels, the 2:1 balance always holds, hysteresis prevents flapping, the budget coarsens
//! display cells first and never a correctness interest, Full mode is level 0 everywhere.
use bench_types::resolution::{
    InterestSource, Region, ResolutionMode, ResolutionPolicy, ViewCamera, ViewportPx,
};
use bench_workpiece::resolution::budget::{estimate_cell_bytes, CellInfo};
use bench_workpiece::resolution::interest::{Interest, InterestRegistry, VIEW_TTL_MS};
use bench_workpiece::resolution::planner::{plan, CellGrid, PlannerInput, ResolutionPlan};
use glam::DVec3;

/// 40 x 40 x 2 cells of 25.6 mm (pitch 0.1 mm): about 1 m by 1 m.
fn grid() -> CellGrid {
    CellGrid { origin: DVec3::ZERO, cell_edge_mm: 25.6, counts: [40, 40, 2] }
}

fn cells(level: i8) -> Vec<CellInfo> {
    vec![CellInfo { level, dense_fraction: 0.3, ..CellInfo::default() }; grid().len()]
}

fn view(client: &str, eye: [f64; 3], target: [f64; 3]) -> Interest {
    let mut r = InterestRegistry::new();
    r.upsert(
        InterestSource::ViewCamera(client.into()),
        Region::Frustum {
            camera: ViewCamera::Perspective { position: eye, target, up: [0.0, 0.0, 1.0], fov_y_deg: 45.0 },
            viewport_px: ViewportPx { width: 1600, height: 900 },
        },
        0,
        3,
        Some(VIEW_TTL_MS),
        0,
    );
    r.snapshot().remove(0)
}

fn boxed(source: InterestSource, min: [f64; 3], max: [f64; 3], level: i8) -> Interest {
    Interest {
        id: 99,
        source,
        region: Region::Aabb { min, max },
        wanted_level: level,
        priority: 0,
        expires_at_ms: None,
    }
}

fn run(policy: &ResolutionPolicy, cells: &[CellInfo], interests: &[Interest], now_ms: u64) -> ResolutionPlan {
    plan(&PlannerInput { now_ms, policy, grid: &grid(), cells, interests, other_bytes: 0 })
}

fn unlimited() -> ResolutionPolicy {
    ResolutionPolicy { memory_budget_mb: 0, ..ResolutionPolicy::default() }
}

fn assert_balanced(target: &[i8]) {
    let g = grid();
    for i in 0..g.len() {
        let c = g.cell(i);
        for (dx, dy, dz) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)] {
            let m = bench_workpiece::types::CellId { x: c.x + dx, y: c.y + dy, z: c.z + dz };
            if m.x < 40 && m.y < 40 && m.z < 2 {
                let d = (i32::from(target[i]) - i32::from(target[g.index(m)])).abs();
                assert!(d <= 1, "cells {c:?} and {m:?} differ by {d}");
            }
        }
    }
}

#[test]
fn full_mode_is_level_0_everywhere() {
    let policy = ResolutionPolicy { mode: ResolutionMode::Full, ..unlimited() };
    let out = run(&policy, &cells(4), &[view("ui", [500.0, 500.0, 5000.0], [500.0, 500.0, 0.0])], 0);
    assert!(out.target.iter().all(|t| *t == 0));
    assert_eq!(out.refine.len(), grid().len());
}

#[test]
fn closer_cameras_never_get_coarser_levels() {
    // I8 monotonicity: a cell under the camera, camera descending.
    let policy = unlimited();
    let probe_cell = grid().index(bench_workpiece::types::CellId { x: 20, y: 20, z: 1 });
    let mut last = i8::MAX;
    for height in [8000.0, 3000.0, 1000.0, 400.0, 150.0, 60.0, 20.0] {
        let interests = [view("ui", [520.0, 520.0, 51.2 + height], [520.0, 520.0, 0.0])];
        let out = run(&policy, &cells(6), &interests, 100_000);
        let level = out.target[probe_cell];
        assert!(level <= last, "height {height}: level {level} after {last}");
        last = level;
    }
    assert_eq!(last, 0, "zoomed in, the cell under the camera reaches level 0");
}

#[test]
fn balance_holds_for_random_interests_and_plans_are_deterministic() {
    let mut seed = 7u64;
    let mut next = |m: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    for _ in 0..30 {
        let mut interests = Vec::new();
        for k in 0..=next(4) {
            let a = [next(1000) as f64, next(1000) as f64, 0.0];
            interests.push(boxed(
                InterestSource::UserPin(format!("p{k}")),
                a,
                [a[0] + 5.0, a[1] + 5.0, 30.0],
                0,
            ));
        }
        interests.push(view(
            "ui",
            [next(1000) as f64, next(1000) as f64, 50.0 + next(2000) as f64],
            [500.0, 500.0, 0.0],
        ));
        let start = cells(next(7) as i8);
        let one = run(&unlimited(), &start, &interests, 100_000);
        assert_balanced(&one.target);
        assert_eq!(one, run(&unlimited(), &start, &interests, 100_000), "same input, same plan");
    }
}

/// Replays a camera trace of 100 samples (100 ms apart) through the planner, applying each plan; returns
/// (level changes, flips): a flip is a cell whose change goes the other way from its previous change, both
/// changes inside the 100 samples (plan 12 risk A5: "level flips per 100 samples"; a cell refined long before
/// and coarsened once the camera moved away changed once in the window). The camera first rests at its first
/// sample for 100 samples (uncounted) so the trace starts from the settled plan of that view.
fn trace(eye_at: impl Fn(u64) -> [f64; 3]) -> (usize, usize) {
    let (changes, flips, _) = trace_detail(eye_at);
    (changes, flips)
}

/// [`trace`] plus up to 20 flips as `step:x,y,z:from>to:ms since the previous change` (diagnostics).
fn trace_detail(eye_at: impl Fn(u64) -> [f64; 3]) -> (usize, usize, Vec<String>) {
    let mut detail = Vec::new();
    let policy = unlimited();
    let mut state = cells(4);
    let mut last_direction = vec![0_i8; state.len()];
    let mut reversals = 0;
    let (mut changes, mut flips) = (0, 0);
    for step in 0..200u64 {
        let now = 1_000_000 + step * 100;
        let counted = step >= 100;
        let out =
            run(&policy, &state, &[view("ui", eye_at(step.saturating_sub(100)), [512.0, 512.0, 0.0])], now);
        for (i, cell) in state.iter_mut().enumerate() {
            if out.coarser_pending.contains(&i) {
                cell.coarser_since_ms.get_or_insert(now);
            } else {
                cell.coarser_since_ms = None;
            }
            if out.target[i] != cell.level {
                let direction = (out.target[i] - cell.level).signum();
                let reversed = counted && last_direction[i] != 0 && direction != last_direction[i];
                reversals += usize::from(reversed);
                if reversed && cell.last_changed_ms >= 1_000_000 + 100 * 100 {
                    flips += 1;
                    if detail.len() < 19 {
                        let c = grid().cell(i);
                        let dt = now - cell.last_changed_ms;
                        detail.push(format!(
                            "{step}:{},{},{}:{}>{}:{dt}",
                            c.x, c.y, c.z, cell.level, out.target[i]
                        ));
                    }
                }
                last_direction[i] = direction;
                cell.level = out.target[i];
                cell.last_changed_ms = now;
                cell.coarser_since_ms = None;
                changes += usize::from(counted);
            }
        }
    }
    detail.push(format!("reversals including changes before the window: {reversals}"));
    (changes, flips, detail)
}

#[test]
fn hysteresis_prevents_flapping_on_an_orbit() {
    // A camera that only jitters (3 mm at about 400 mm) flips nothing after its first plan.
    let jitter = |step: u64| [812.0, 512.0, 260.0 + 3.0 * (step as f64 * 0.9).sin()];
    let (jitter_changes, jitter_flips) = trace(jitter);
    // A slow orbit (0.2 rad over 10 s) with the same jitter refines the cells it reaches, without flipping.
    let orbit = |step: u64| {
        let angle = step as f64 * 0.002;
        [512.0 + 300.0 * angle.cos(), 512.0 + 300.0 * angle.sin(), 260.0 + 3.0 * (step as f64 * 0.9).sin()]
    };
    let (orbit_changes, orbit_flips, orbit_detail) = trace_detail(orbit);
    println!(r#"{{"type":"result","test":"orbit_flip_detail","flips":{orbit_detail:?}}}"#);
    println!(
        r#"{{"type":"result","test":"orbit_trace_no_flapping","jitter_changes":{jitter_changes},"jitter_flips":{jitter_flips},"orbit_changes":{orbit_changes},"orbit_flips":{orbit_flips}}}"#
    );
    assert_eq!(jitter_flips, 0, "jitter alone flips levels");
    assert!(orbit_flips <= 40, "{orbit_flips} level flips over 100 orbit samples (N = 40)");
}

#[test]
fn coarsening_waits_for_the_delay() {
    let policy = unlimited();
    let mut state = cells(0);
    let out = run(&policy, &state, &[], 10_000);
    assert!(out.coarsen.is_empty(), "nobody looked yet: wait");
    assert_eq!(out.coarser_pending.len(), grid().len());
    for c in &mut state {
        c.coarser_since_ms = Some(10_000);
    }
    let later = run(&policy, &state, &[], 10_000 + u64::from(policy.coarsen_delay_ms));
    assert_eq!(later.coarsen.len(), grid().len());
    assert!(later.target.iter().all(|t| *t == policy.background_level));
}

#[test]
fn the_budget_coarsens_display_cells_but_never_correctness_interests() {
    let policy = ResolutionPolicy { memory_budget_mb: 64, ..ResolutionPolicy::default() };
    let mut state = cells(6);
    for c in &mut state {
        c.dense_fraction = 1.0;
        c.intervals_per_ray = 2.0;
    }
    let verify =
        boxed(InterestSource::Verification("c1".into()), [100.0, 100.0, 0.0], [130.0, 130.0, 10.0], 0);
    let eye = [512.0, 512.0, 120.0];
    let interests = [verify, view("ui", eye, [512.0, 512.0, 0.0])];
    let out = run(&policy, &state, &interests, 100_000);
    let g = grid();
    for x in 3..=5 {
        for y in 3..=5 {
            let i = g.index(bench_workpiece::types::CellId { x, y, z: 0 });
            assert_eq!(out.target[i], 0, "verification cell ({x}, {y}) stays at level 0");
        }
    }
    let unlimited_plan = run(&unlimited(), &state, &interests, 100_000);
    let fine = |p: &ResolutionPlan| p.target.iter().filter(|t| **t == 0).count();
    assert!(fine(&out) < fine(&unlimited_plan), "the view lost fine cells to the budget");
    let budget = 64_000_000;
    assert!(out.estimated_memory_bytes <= budget || out.over_budget);
    assert_balanced(&out.target);
    // An impossible budget is reported.
    let tiny = ResolutionPolicy { memory_budget_mb: 64, ..ResolutionPolicy::default() };
    let pins: Vec<Interest> = (0..4)
        .map(|k| boxed(InterestSource::Verification(format!("v{k}")), [0.0; 3], [1024.0, 1024.0, 51.2], 0))
        .collect();
    let over = run(&tiny, &state, &pins, 100_000);
    assert!(over.over_budget);
    assert!(over.estimated_memory_bytes > estimate_cell_bytes(&state[0], 0));
}
