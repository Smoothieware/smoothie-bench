//! Property tests of plan 12 AR-07 (invariants I1, I2, I3) and AR-09 (I4): random mill sweeps interleaved with
//! random level walks of the cells of a two-cell stock.
//! - I1: every sampled stored ray equals the ray oracle at its level.
//! - I2: the result equals a workpiece set to the final levels first and then edited (level history is
//!   irrelevant).
//! - I3: every sampled stored ray at level k equals the level-0 ray of a Full build at the same position.
//! - I4: refinement jobs run on 16 threads and swapped in reverse order give the same tiles as serial ones.
// Exact equality is the property under test.
#![allow(clippy::float_cmp)]
mod common;

use bench_types::SimTime;
use bench_workpiece::ops::{EditOp, InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{Axis, CellId, Interval, MaterialId};
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, block, cut, flat};
use glam::DVec3;
use proptest::prelude::*;

const PITCH: f64 = 0.2;
/// Two cells of 51.2 mm along X.
const SIZE: DVec3 = DVec3::new(60.0, 30.0, 10.0);
const CELLS: [CellId; 2] = [CellId { x: 0, y: 0, z: 0 }, CellId { x: 1, y: 0, z: 0 }];

fn optimized(background: i8) -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "prop",
        DVec3::ZERO,
        SIZE,
        PITCH,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = background;
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn stored(wp: &TriDexelWorkpiece, axis: Axis, level: i8, a: u32, b: u32, w: i32) -> Vec<Interval> {
    let (id, index) = wp.dims().tile_of_ray(axis, level, a, b, w);
    wp.tile(&id).and_then(|t| t.ray(index)).map(<[_]>::to_vec).unwrap_or_default()
}

fn same(x: &[Interval], y: &[Interval]) -> bool {
    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.bits_eq(q))
}

/// A sweep of a flat end mill between two random points (tool tips), some of them below the top face.
fn sweep() -> impl Strategy<Value = EditOp> {
    (2.0..12.0f64, -5.0..65.0f64, -5.0..35.0f64, -5.0..65.0f64, -5.0..35.0f64, 4.0..11.0f64)
        .prop_map(|(d, x0, y0, x1, y1, z)| cut(&flat(d), DVec3::new(x0, y0, z), DVec3::new(x1, y1, z), PITCH))
}

/// Checks I1 and I3 on a sample of the stored rays of `wp`.
fn check_rays(wp: &TriDexelWorkpiece, full: &TriDexelWorkpiece) {
    let last = wp.op_log().len() as u64;
    let ids: Vec<_> = wp.tiles().map(|(id, _)| *id).collect();
    for id in ids {
        let edge = u32::from(bench_workpiece::types::tile_edge(id.level));
        for index in [0, 7, edge as usize * 13 + 3, (edge * edge - 1) as usize] {
            let (a, b) = bench_workpiece::lattice::LatticeDims::ray_of_tile(&id, index);
            if !wp.dims().ray_present(id.axis, id.level, a, b) {
                continue;
            }
            let got = stored(wp, id.axis, id.level, a, b, id.w);
            let oracle = wp.evaluate_ray_at(id.axis, id.level, a, b, id.w, last).expect("oracle");
            assert!(same(&got, &oracle), "I1: {id} ray {index}");
            let k = u32::try_from(id.level).expect("level >= 0");
            let fine = stored(full, id.axis, 0, a << k, b << k, id.w);
            assert!(same(&got, &fine), "I3: {id} ray {index}");
        }
    }
}

#[test]
fn precision_ray_between_base_rays_uses_its_own_cells_edits() {
    let mut workpiece = optimized(4);
    apply(
        &mut workpiece,
        &EditOp::SubtractBox { min: DVec3::new(53.0, 2.0, 8.0), max: DVec3::new(55.0, 4.0, 10.0) },
    );
    let last = workpiece.op_log().len() as u64;
    // At level -1 these rays pass through X=53.9 and Y=3.1, between level-0 rays in the second X cell.
    let cut_ray = workpiece.evaluate_ray_at(Axis::Z, -1, 539, 31, 0, last).expect("precision ray");
    let intact_ray = workpiece.evaluate_ray_at(Axis::Z, -1, 41, 31, 0, last).expect("intact ray");
    assert_eq!(cut_ray.last().expect("cut stock").hi, 8.0);
    assert_eq!(intact_ray.last().expect("intact stock").hi, 10.0);
}

#[test]
fn continuous_oracle_ray_does_not_round_across_a_machined_edge() {
    let mut workpiece = optimized(4);
    apply(
        &mut workpiece,
        &EditOp::SubtractBox { min: DVec3::new(53.0, 2.0, 8.0), max: DVec3::new(55.0, 4.0, 10.0) },
    );
    let last = workpiece.op_log().len() as u64;
    for (x, expected_top) in [(52.9999, 10.0), (53.0001, 8.0), (54.9999, 8.0), (55.0001, 10.0)] {
        let ray = workpiece.evaluate_ray_at_position(Axis::Z, (x, 3.13), 0, last).expect("continuous ray");
        assert_eq!(ray.last().expect("stock under ray").hi, expected_top);
    }
    assert!(workpiece.evaluate_ray_at_position(Axis::Z, (-0.0001, 3.13), 0, last).unwrap().is_empty());
}

#[test]
fn sphere_contact_finds_pocket_floor_and_skips_rejected_material() {
    let mut workpiece = optimized(4);
    apply(
        &mut workpiece,
        &EditOp::SubtractBox { min: DVec3::new(53.0, 2.0, 8.0), max: DVec3::new(55.0, 4.0, 10.0) },
    );
    let centre = DVec3::new(54.0, 3.0, 9.0);
    let query = |radius| workpiece.sphere_contact(centre, radius, 0.05, |_| true).expect("contact query");
    assert!(query(0.99).is_none());
    let hit = query(1.0).expect("contact with pocket floor");
    assert_eq!(hit.point_mm, DVec3::new(54.0, 3.0, 8.0));
    assert_eq!(hit.distance_mm, 1.0);
    assert!(workpiece.sphere_contact(centre, 1.0, 0.05, |_| false).unwrap().is_none());
    let side = workpiece
        .sphere_contact(DVec3::new(60.5, 3.1, 8.3), 0.5, 0.05, |_| true)
        .unwrap()
        .expect("contact with side");
    assert_eq!(side.point_mm, DVec3::new(60.0, 3.1, 8.3));
    assert!(workpiece.sphere_contact(centre, 1.0, 0.00001, |_| true).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, ..ProptestConfig::default() })]

    #[test]
    fn level_walks_match_the_oracle_a_direct_build_and_full_resolution(
        ops in prop::collection::vec(sweep(), 1..5),
        walk in prop::collection::vec((0usize..2, 0i8..5), 1..6),
        background in 1i8..5,
    ) {
        let mut wp = optimized(background);
        let mut full = block("full", SIZE, PITCH);
        // Interleave: after op i, walk step i (the remaining steps run after the last op).
        for (i, op) in ops.iter().enumerate() {
            apply(&mut wp, op);
            apply(&mut full, op);
            if let Some((c, level)) = walk.get(i) {
                wp.set_cell_level_now(CELLS[*c], *level, SimTime(1)).expect("level change");
            }
        }
        for (c, level) in walk.iter().skip(ops.len()) {
            wp.set_cell_level_now(CELLS[*c], *level, SimTime(1)).expect("level change");
        }
        check_rays(&wp, &full);

        // I2: the same final levels set before any edit.
        let mut direct = optimized(background);
        for cell in CELLS {
            direct.set_cell_level_now(cell, wp.level_of(cell), SimTime(1)).expect("level change");
        }
        for op in &ops {
            apply(&mut direct, op);
        }
        prop_assert_eq!(wp.checksum(), direct.checksum(), "I2: levels {:?}", CELLS.map(|c| wp.level_of(c)));
    }
}

#[test]
fn refinements_on_16_threads_swapped_in_reverse_equal_serial_ones() {
    let ops: Vec<EditOp> = (0..6)
        .map(|i| {
            let y = 3.0 + 4.5 * f64::from(i);
            cut(&flat(6.0), DVec3::new(-4.0, y, 8.5), DVec3::new(64.0, y + 1.0, 8.0), PITCH)
        })
        .collect();
    let edited = || {
        let mut wp = optimized(3);
        for op in &ops {
            apply(&mut wp, op);
        }
        wp
    };
    let mut serial = edited();
    for cell in CELLS {
        serial.set_cell_level_now(cell, 0, SimTime(1)).expect("refine");
    }
    let mut parallel = edited();
    parallel.set_threads(16).expect("pool");
    // Every job is prepared before any swap; 16 threads each run a copy of the jobs (the first copy's result
    // is kept), then the results are swapped in reverse cell order.
    let jobs: Vec<_> =
        CELLS.iter().map(|c| parallel.prepare_level_change(*c, 0).expect("prepare").expect("job")).collect();
    let mut results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = jobs.into_iter().map(|job| s.spawn(move || job.run().expect("run"))).collect();
        let extra: Vec<_> = (0..14)
            .map(|i| {
                let job = serial_job(&edited(), CELLS[i % 2]);
                s.spawn(move || job.run().expect("run"))
            })
            .collect();
        for h in extra {
            drop(h.join().expect("thread"));
        }
        handles.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    while let Some(result) = results.pop() {
        parallel.finish_level_change(result, SimTime(2)).expect("swap");
    }
    assert_eq!(parallel.checksum(), serial.checksum());
    for cell in CELLS {
        assert_eq!(parallel.level_of(cell), 0);
    }
}

/// A refinement job of `cell` to level 0 on its own copy of the workpiece (background load for the I4 test).
fn serial_job(wp: &TriDexelWorkpiece, cell: CellId) -> bench_workpiece::engine::levels::LevelJob {
    wp.prepare_level_change(cell, 0).expect("prepare").expect("job")
}

/// A case the property test found: a tile an edit looks at without changing stays in its compact form, so a
/// cell walked to level 0 and back equals one that stayed at level 1.
#[test]
fn an_untouched_tile_keeps_its_representation() {
    let op = cut(
        &flat(6.407_079_673_325_342),
        DVec3::new(0.0, 0.0, 4.0),
        DVec3::new(56.237_271_879_482_32, 12.848_475_377_669_265, 4.0),
        PITCH,
    );
    let (mut walked, mut direct) = (optimized(1), optimized(1));
    apply(&mut walked, &op);
    for level in [0, 1] {
        walked.set_cell_level_now(CELLS[0], level, SimTime(1)).expect("level change");
    }
    apply(&mut direct, &op);
    assert_eq!(walked.checksum(), direct.checksum());
}
