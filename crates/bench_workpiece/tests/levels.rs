//! Per-cell levels (plan 12 AR-02 and AR-06 to AR-09, invariants I1 to I3): nested lattices are exact, a
//! refined cell equals a cell built at full resolution, coarsening copies the kept rays, and level changes that
//! race with edits or resets come out right.
mod common;

use bench_types::SimTime;
use bench_workpiece::journal::{ChangeKind, JournalRead};
use bench_workpiece::ops::{InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::resolution::geometry::{tiles_of_cell, CellLevels};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{Axis, CellId, Interval, MaterialId, TileId};
use bench_workpiece::validate::{validate, ValidationLevel};
use bench_workpiece::{TriDexelWorkpiece, WorkpieceError};
use common::{apply, block, face_and_pocket};
use glam::DVec3;

const PITCH: f64 = 0.1;
const SIZE: DVec3 = DVec3::new(40.0, 40.0, 20.0);

fn milled_full() -> TriDexelWorkpiece {
    let mut wp = block("full", SIZE, PITCH);
    for op in &face_and_pocket(PITCH).0 {
        apply(&mut wp, op);
    }
    wp
}

fn optimized(background: i8) -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "opt",
        DVec3::ZERO,
        SIZE,
        PITCH,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = background;
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn stored_ray(wp: &TriDexelWorkpiece, axis: Axis, level: i8, a: u32, b: u32, w: i32) -> Vec<Interval> {
    let (id, index) = wp.dims().tile_of_ray(axis, level, a, b, w);
    wp.tile(&id).and_then(|t| t.ray(index)).map(<[_]>::to_vec).unwrap_or_default()
}

fn same(x: &[Interval], y: &[Interval]) -> bool {
    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.bits_eq(q))
}

/// Every ray of the tiles of `cell` in `wp` equals the level-0 ray at the same position in `full`.
fn assert_cell_matches_full(wp: &TriDexelWorkpiece, full: &TriDexelWorkpiece, cell: CellId) {
    let level = wp.level_of(cell);
    let k = u32::try_from(level).expect("level >= 0");
    for id in tiles_of_cell(wp.dims(), cell, level) {
        let edge = u32::from(bench_workpiece::types::tile_edge(level));
        for index in 0..(edge * edge) as usize {
            let (a, b) = bench_workpiece::lattice::LatticeDims::ray_of_tile(&id, index);
            if !wp.dims().ray_present(id.axis, level, a, b) {
                continue;
            }
            let got = stored_ray(wp, id.axis, level, a, b, id.w);
            let want = stored_ray(full, id.axis, 0, a << k, b << k, id.w);
            assert!(same(&got, &want), "{id} ray ({a}, {b}) at level {level}: {got:?} != {want:?}");
        }
    }
}

fn cells() -> Vec<CellId> {
    (0..2).flat_map(|x| (0..2).map(move |y| CellId { x, y, z: 0 })).collect()
}

#[test]
fn optimized_creation_uses_the_background_level() {
    let wp = optimized(4);
    assert_eq!(wp.cell_levels().default_level(), 4);
    assert!(wp.tiles().all(|(id, _)| id.level == 4));
    assert!(wp.notes().is_empty(), "no fallback note: {:?}", wp.notes());
    let full = block("full", SIZE, PITCH);
    assert!(full.tiles().all(|(id, _)| id.level == 0));
}

#[test]
fn every_level_keeps_the_level_0_rays_it_shares_bit_for_bit() {
    // I1 nested lattices: the same ops at a uniform level k give, on every kept ray, the level-0 intervals.
    let full = milled_full();
    for level in 1..=6 {
        let mut wp = block("k", SIZE, PITCH);
        wp.force_uniform_level(level, SimTime(0)).expect("level");
        for op in &face_and_pocket(PITCH).0 {
            apply(&mut wp, op);
        }
        for cell in cells() {
            assert_cell_matches_full(&wp, &full, cell);
        }
        let report = validate(&wp, ValidationLevel::Full);
        assert!(report.ok(), "level {level}: {report:?}");
    }
}

#[test]
fn refine_keeps_existing_rays_and_equals_a_full_build() {
    // I2: a cell refined from level 3 to level 0 after the edits equals the cell edited at level 0 throughout.
    let full = milled_full();
    let mut wp = optimized(3);
    for op in &face_and_pocket(PITCH).0 {
        apply(&mut wp, op);
    }
    let cell = CellId { x: 0, y: 0, z: 0 };
    let before: Vec<(TileId, Vec<Interval>)> = tiles_of_cell(wp.dims(), cell, 3)
        .into_iter()
        .map(|id| (id, stored_ray(&wp, id.axis, 3, id.u as u32 * 32, id.v as u32 * 32, id.w)))
        .collect();
    let version = wp.set_cell_level_now(cell, 0, SimTime(1)).expect("refine").expect("changed");
    assert_eq!(wp.level_of(cell), 0);
    assert_cell_matches_full(&wp, &full, cell);
    for (id, ray) in before {
        let kept = stored_ray(&wp, id.axis, 0, id.u as u32 * 32 * 8, id.v as u32 * 32 * 8, id.w);
        assert!(same(&ray, &kept), "kept ray of {id} changed");
    }
    let JournalRead::Changes(last) = wp.journal().changes_since(version - 1) else { panic!("journal") };
    assert!(matches!(
        last.last().map(|c| &c.kind),
        Some(ChangeKind::TileLevelChanged { from: 3, to: 0, .. })
    ));
    // Other cells keep their level and content.
    for other in cells().into_iter().filter(|c| *c != cell) {
        assert_eq!(wp.level_of(other), 3);
        assert_cell_matches_full(&wp, &full, other);
    }
    // A direct one-cell rebuild bypasses the planner's neighbour balancing.
    let report = validate(&wp, ValidationLevel::Full);
    assert_eq!(report.disagreements, 0);
    assert_eq!(report.ray_errors.len(), 1, "{report:?}");
    assert!(report.ray_errors[0].starts_with("I13: unbalanced adjacent cells"));
}

#[test]
fn coarsening_copies_the_kept_rays() {
    let full = milled_full();
    let mut wp = milled_full();
    for cell in cells() {
        wp.set_cell_level_now(cell, 2 + cell.x as i8, SimTime(1)).expect("coarsen");
        assert_cell_matches_full(&wp, &full, cell);
    }
    // And back to level 0: equal to the never-coarsened workpiece.
    for cell in cells() {
        wp.set_cell_level_now(cell, 0, SimTime(2)).expect("refine");
    }
    assert_eq!(wp.checksum(), full.checksum());
}

#[test]
fn edits_logged_while_a_refinement_runs_are_applied_at_the_swap() {
    // I4/I5: the job is prepared, more ops arrive, then the worker result is swapped in.
    let full = milled_full();
    let (ops, _) = face_and_pocket(PITCH);
    let (first, rest) = ops.split_at(ops.len() / 2);
    let mut wp = optimized(2);
    for op in first {
        apply(&mut wp, op);
    }
    let cell = CellId { x: 1, y: 0, z: 0 };
    let job = wp.prepare_level_change(cell, 0).expect("prepare").expect("job");
    assert!(job.is_refine());
    let worker = std::thread::spawn(move || job.run());
    for op in rest {
        apply(&mut wp, op);
    }
    let result = worker.join().expect("worker").expect("run");
    wp.finish_level_change(result, SimTime(3)).expect("swap");
    assert_cell_matches_full(&wp, &full, cell);
}

#[test]
fn a_reset_makes_a_pending_refinement_stale() {
    let mut wp = optimized(2);
    let cell = CellId { x: 0, y: 1, z: 0 };
    let job = wp.prepare_level_change(cell, 0).expect("prepare").expect("job");
    let result = job.run().expect("run");
    apply(
        &mut wp,
        &bench_workpiece::ops::EditOp::Reset { shape: InitialShape::Block { material: MaterialId(1) } },
    );
    let err = wp.finish_level_change(result, SimTime(1)).expect_err("stale");
    assert!(matches!(err, WorkpieceError::RefineStale(_)), "{err}");
    assert_eq!(err.code(), "RES_REFINE_STALE");
    assert_eq!(wp.level_of(cell), 2);
}

#[test]
fn the_oracle_agrees_with_mixed_level_tiles() {
    let mut wp = optimized(3);
    for op in &face_and_pocket(PITCH).0 {
        apply(&mut wp, op);
    }
    wp.set_cell_level_now(CellId { x: 1, y: 1, z: 0 }, 1, SimTime(1)).expect("refine");
    let last = wp.op_log().len() as u64;
    for (id, _) in wp.tiles().map(|(id, t)| (*id, t.clone())).collect::<Vec<_>>() {
        let edge = u32::from(bench_workpiece::types::tile_edge(id.level));
        for index in [0usize, 5, (edge * edge - 1) as usize] {
            let (a, b) = bench_workpiece::lattice::LatticeDims::ray_of_tile(&id, index);
            if !wp.dims().ray_present(id.axis, id.level, a, b) {
                continue;
            }
            let oracle = wp.evaluate_ray_at(id.axis, id.level, a, b, id.w, last).expect("oracle");
            assert!(same(&stored_ray(&wp, id.axis, id.level, a, b, id.w), &oracle), "{id} ray {index}");
        }
    }
}

#[test]
fn volume_uses_the_pitch_of_each_level() {
    let full = milled_full();
    let total = full.volume().total_mm3;
    for level in [2, 4] {
        let mut wp = milled_full();
        wp.force_uniform_level(level, SimTime(1)).expect("level");
        let v = wp.volume().total_mm3;
        // Coarse rays stand for 2^k x 2^k level-0 rays; the stock volume (32,000 mm^3) stays exact on the
        // block, only the milled walls move by at most one coarse pitch.
        assert!((v - total).abs() < 0.05 * total, "level {level}: {v} vs {total}");
    }
    let stock = optimized(4).volume().total_mm3;
    assert!((stock - block("s", SIZE, PITCH).volume().total_mm3).abs() < 40.0 * 40.0 * 1.6, "{stock}");
}

#[test]
fn full_mode_switch_rebuilds_every_cell_at_level_0() {
    let full = milled_full();
    let mut wp = optimized(4);
    for op in &face_and_pocket(PITCH).0 {
        apply(&mut wp, op);
    }
    wp.set_mode(ResolutionMode::Full, SimTime(1)).expect("full");
    assert_eq!(wp.checksum(), full.checksum());
    assert!(wp.cell_levels().is_uniform());
    let rebuilt = wp.replay_at(&CellLevels::uniform(0)).expect("replay");
    assert_eq!(rebuilt.len(), full.tiles().count());
}

#[test]
fn sbwp_round_trips_mixed_levels() {
    let mut wp = optimized(3);
    for op in &face_and_pocket(PITCH).0 {
        apply(&mut wp, op);
    }
    wp.set_cell_level_now(CellId { x: 0, y: 1, z: 0 }, 0, SimTime(1)).expect("refine");
    let bytes = bench_workpiece::export::encode_sbwp(&wp);
    let back = bench_workpiece::export::decode_sbwp(&bytes, 2).expect("decode");
    assert_eq!(back.checksum(), wp.checksum());
    assert_eq!(back.cell_levels(), wp.cell_levels());
}

#[test]
fn heightfield_upsamples_coarse_cells() {
    let mut wp = optimized(2);
    wp.set_cell_level_now(CellId { x: 0, y: 0, z: 0 }, 0, SimTime(1)).expect("refine");
    let hf = bench_workpiece::export::full_heightfield(&wp);
    assert!(hf.upsampled);
    let level0 = bench_workpiece::export::full_heightfield(&block("b", SIZE, PITCH));
    assert!(!level0.upsampled);
    let bits = |v: &[f32]| v.iter().map(|t| t.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&hf.top), bits(&level0.top), "a flat block looks the same at every level");
    assert_eq!(hf.encode()[5] & 4, 4, "flag bit 2");
}
