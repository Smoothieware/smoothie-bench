//! Level-independent safety checks (plan 12 AR-12, invariant I6): `sweep_overlaps` gives the same answer on an
//! Optimized workpiece with coarse cells as on the Full one, including a planted collision that falls between
//! the coarse rays and a near miss that a coarse screen would flag.
mod common;

use bench_workpiece::ops::{EditOp, InitialShape, ResolutionMode, StampSweep, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, block, cut, flat};
use glam::DVec3;

const PITCH: f64 = 0.1;
const SIZE: DVec3 = DVec3::new(20.0, 20.0, 10.0);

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

fn sweep(diameter: f64, a: DVec3, b: DVec3) -> StampSweep {
    match cut(&flat(diameter), a, b, PITCH) {
        EditOp::Subtract { sweep } => sweep,
        _ => unreachable!(),
    }
}

/// Two slots 0.6 mm apart (y 7.3 to 7.9) leave a thin wall whose level-0 rays are not stored at level 3 (0.8 mm spacing).
fn milled(wp: &mut TriDexelWorkpiece) {
    let tool = flat(4.0);
    apply(wp, &cut(&tool, DVec3::new(-5.0, 5.3, 6.0), DVec3::new(25.0, 5.3, 6.0), PITCH));
    apply(wp, &cut(&tool, DVec3::new(-5.0, 9.9, 6.0), DVec3::new(25.0, 9.9, 6.0), PITCH));
}

#[test]
fn coarse_cells_answer_like_full_resolution() {
    let mut full = block("full", SIZE, PITCH);
    let mut coarse = optimized(3);
    milled(&mut full);
    milled(&mut coarse);
    assert!(
        coarse.cell_levels().levels_in_use().any(|l| l > 0),
        "the optimized workpiece keeps coarse cells"
    );
    // Thin wall between y = 7.3 and y = 7.9, top at z = 10; slot floors at z = 6.
    let cases = [
        // Planted violation: a 0.3 mm tool through the wall, between the coarse rays (the level-3 rays sit at
        // multiples of 0.8 mm: y = 7.2 and 8.0 are both in the slots; the tool spans y 7.45 to 7.75).
        (
            "wall hit between coarse rays",
            sweep(0.3, DVec3::new(2.0, 7.6, 7.0), DVec3::new(18.0, 7.6, 7.0)),
            true,
        ),
        // False candidate: the coarse box of the same tool in the slot meets the wall's cell, the body does not.
        ("inside the slot", sweep(1.0, DVec3::new(2.0, 5.3, 7.0), DVec3::new(18.0, 5.3, 7.0)), false),
        ("above the stock", sweep(2.0, DVec3::new(2.0, 2.0, 12.0), DVec3::new(18.0, 18.0, 12.0)), false),
        ("slot floor", sweep(1.0, DVec3::new(2.0, 5.3, 5.9), DVec3::new(18.0, 5.3, 5.9)), true),
        ("through the block", sweep(2.0, DVec3::new(-5.0, 15.0, 8.0), DVec3::new(25.0, 15.0, 8.0)), true),
    ];
    for (name, s, want) in &cases {
        for cutting_only in [false, true] {
            let at_full = full.sweep_overlaps(s, cutting_only).expect("full query");
            let at_coarse = coarse.sweep_overlaps(s, cutting_only).expect("coarse query");
            assert_eq!(at_full, *want, "{name}: full resolution");
            assert_eq!(at_coarse, at_full, "{name}: optimized must match full (cutting_only {cutting_only})");
        }
    }
}

#[test]
fn coarse_check_of_an_unedited_cell_uses_the_initial_shape() {
    let wp = optimized(4);
    let thin = sweep(0.2, DVec3::new(3.3, 3.3, 12.0), DVec3::new(3.3, 3.3, 9.5));
    assert!(wp.sweep_overlaps(&thin, false).expect("query"), "a plunge into untouched stock hits");
    let outside = sweep(0.2, DVec3::new(-3.0, 3.3, 5.0), DVec3::new(-1.0, 3.3, 5.0));
    assert!(!wp.sweep_overlaps(&outside, false).expect("query"));
    let checksum = wp.checksum();
    let _ = wp.sweep_overlaps(&thin, true);
    assert_eq!(wp.checksum(), checksum, "the query is read-only");
}
