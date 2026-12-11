//! The level-0 confirmation cache of coarse cells (plan 12 AR-12, `engine/confirm_cache.rs`) against the ray
//! oracle: after random sequences of removals, additions, boxes and resets, every cached block ray is
//! bit-identical to `evaluate_ray_at` at level 0, and `sweep_overlaps` on the coarse workpiece answers like
//! the same edits made at Full resolution (invariant I6).
mod common;

use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{AddParams, EditOp, InitialShape, ResolutionMode, StampSweep, WorkpieceConfig};
use bench_workpiece::ray_ops::AddPolicy;
use bench_workpiece::types::{Axis, MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use common::{block, cut, flat};
use glam::DVec3;
use proptest::prelude::*;

const PITCH: f64 = 0.2;
/// Two cells along X (51.2 mm each at this pitch).
const SIZE: DVec3 = DVec3::new(60.0, 20.0, 10.0);

fn optimized() -> TriDexelWorkpiece {
    let mut cfg =
        WorkpieceConfig::new("cc", DVec3::ZERO, SIZE, PITCH, InitialShape::Block { material: MaterialId(1) });
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = 3;
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn sweep_of(op: EditOp) -> StampSweep {
    match op {
        EditOp::Subtract { sweep } => sweep,
        _ => unreachable!("cut builds a subtract"),
    }
}

/// One random edit: a cut, a deposit, a box removal, a box addition or a reset.
fn edit() -> impl Strategy<Value = EditOp> {
    let point = || (-3.0..63.0f64, -3.0..23.0f64, 2.0..12.0f64).prop_map(|(x, y, z)| DVec3::new(x, y, z));
    prop_oneof![
        4 => (1.0..8.0f64, point(), point()).prop_map(|(d, a, b)| cut(&flat(d), a, b, PITCH)),
        2 => (0.4..3.0f64, point(), point()).prop_map(|(d, a, b)| EditOp::Add {
            sweep: sweep_of(cut(&flat(d), a, b, PITCH)),
            params: AddParams { material: MaterialId(2), policy: AddPolicy::KeepExisting, flags: 0 },
        }),
        1 => (point(), point()).prop_map(|(a, b)| EditOp::SubtractBox { min: a.min(b), max: a.max(b) }),
        1 => (point(), point()).prop_map(|(a, b)| EditOp::AddBox {
            min: a.min(b),
            max: a.max(b),
            material: MaterialId(3),
            tag: TagId(1),
        }),
        1 => Just(EditOp::Reset { shape: InitialShape::Block { material: MaterialId(1) } }),
    ]
}

fn apply(wp: &mut TriDexelWorkpiece, op: &EditOp) {
    wp.apply(op, SimTime(0), &ChangeSource::Process("test".into())).expect("edit");
}

/// Every ray of a few blocks spread over both cells equals the oracle.
fn check_blocks(wp: &TriDexelWorkpiece) {
    let last = wp.op_log().len() as u64 - 1;
    let (na, nb) = wp.dims().ray_counts(Axis::Z, 0);
    for (bx, by) in [(0, 0), (3, 2), (10, 5), (17, 6), (18, 0)] {
        let rays = wp.confirm_block_rays(bx, by, 0).expect("block");
        for (i, ray) in rays.iter().enumerate() {
            let (a, b) = (bx * 16 + (i as u32 % 16), by * 16 + (i as u32 / 16));
            if a >= na || b >= nb {
                assert!(ray.is_empty(), "rays outside the lattice stay empty");
                continue;
            }
            let oracle = wp.evaluate_ray_at(Axis::Z, 0, a, b, 0, last).expect("oracle");
            assert!(
                ray.len() == oracle.len() && ray.iter().zip(&oracle).all(|(x, y)| x.bits_eq(y)),
                "block ({bx}, {by}) ray ({a}, {b}): cache {ray:?} oracle {oracle:?}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 10, ..ProptestConfig::default() })]

    #[test]
    fn cached_rays_equal_the_oracle_and_checks_equal_full(
        edits in prop::collection::vec(edit(), 1..7),
        probes in prop::collection::vec((0.3..4.0f64, -2.0..62.0f64, -2.0..22.0f64, 3.0..12.0f64, -2.0..62.0f64), 6),
    ) {
        let mut coarse = optimized();
        let mut full = block("full", SIZE, PITCH);
        for op in &edits {
            apply(&mut coarse, op);
            apply(&mut full, op);
            // Interleaving checks with edits exercises stale blocks, hulls and incremental replays.
            check_blocks(&coarse);
            for &(d, x0, y, z, x1) in &probes {
                // An X sweep, a Y sweep across the part and a plunge.
                let y1 = (x1 / 62.0 * 24.0 - 2.0).clamp(-2.0, 22.0);
                let moves = [
                    (DVec3::new(x0, y, z), DVec3::new(x1, y, z)),
                    (DVec3::new(x0, y, z), DVec3::new(x0, y1, z)),
                    (DVec3::new(x0, y, z), DVec3::new(x0, y, z - 3.0)),
                ];
                for (from, to) in moves {
                    let s = sweep_of(cut(&flat(d), from, to, PITCH));
                    for cutting_only in [false, true] {
                        let want = full.sweep_overlaps(&s, cutting_only).expect("full");
                        let got = coarse.sweep_overlaps(&s, cutting_only).expect("coarse");
                        prop_assert_eq!(got, want, "probe d {} {:?} -> {:?} cutting_only {}", d, from, to, cutting_only);
                    }
                }
            }
        }
        prop_assert!(coarse.confirm_cache_bytes() > 0);
    }
}

#[test]
fn a_reset_drops_the_cached_blocks() {
    let mut wp = optimized();
    apply(&mut wp, &cut(&flat(6.0), DVec3::new(-5.0, 10.0, 8.0), DVec3::new(65.0, 10.0, 8.0), PITCH));
    let probe = sweep_of(cut(&flat(1.0), DVec3::new(10.0, 10.0, 9.0), DVec3::new(20.0, 10.0, 9.0), PITCH));
    assert!(!wp.sweep_overlaps(&probe, false).expect("query"), "the slot is empty above its floor");
    apply(&mut wp, &EditOp::Reset { shape: InitialShape::Block { material: MaterialId(1) } });
    assert!(wp.sweep_overlaps(&probe, false).expect("query"), "after the reset the slot is stock again");
    check_blocks(&wp);
}

#[test]
fn a_deposit_after_a_cached_miss_is_seen() {
    let mut wp = optimized();
    apply(&mut wp, &cut(&flat(6.0), DVec3::new(-5.0, 10.0, 8.0), DVec3::new(65.0, 10.0, 8.0), PITCH));
    let probe = sweep_of(cut(&flat(0.5), DVec3::new(10.1, 10.1, 8.5), DVec3::new(12.1, 10.1, 8.5), PITCH));
    assert!(!wp.sweep_overlaps(&probe, false).expect("query"));
    // A bead laid in the slot between two coarse rays: the stale block missed, the additive op must be replayed.
    let bead = EditOp::Add {
        sweep: sweep_of(cut(&flat(0.4), DVec3::new(10.5, 10.1, 8.0), DVec3::new(11.5, 10.1, 8.0), PITCH)),
        params: AddParams { material: MaterialId(2), policy: AddPolicy::KeepExisting, flags: 0 },
    };
    apply(&mut wp, &bead);
    assert!(wp.sweep_overlaps(&probe, false).expect("query"), "the bead is found");
    check_blocks(&wp);
}

#[test]
fn material_added_above_the_stock_top_is_found_at_both_resolutions() {
    // A box laid on the stock top (10 mm): stored in the cell layer above the stock extent, so a pose wholly
    // above the extent must still be checked (a nozzle travelling over a print that rose above the stock).
    let layer = EditOp::AddBox {
        min: DVec3::new(20.0, 5.0, 10.0),
        max: DVec3::new(30.0, 15.0, 10.6),
        material: MaterialId(2),
        tag: TagId(1),
    };
    let probe = sweep_of(cut(&flat(0.4), DVec3::new(18.0, 10.1, 10.3), DVec3::new(32.0, 10.1, 10.3), PITCH));
    let above = sweep_of(cut(&flat(0.4), DVec3::new(18.0, 10.1, 10.7), DVec3::new(32.0, 10.1, 10.7), PITCH));
    for mut wp in [optimized(), block("full", SIZE, PITCH)] {
        assert!(!wp.sweep_overlaps(&probe, false).expect("query"), "nothing above the stock yet");
        apply(&mut wp, &layer);
        assert!(wp.sweep_overlaps(&probe, false).expect("query"), "the added layer is found");
        assert!(!wp.sweep_overlaps(&above, false).expect("query"), "clear above the added layer");
    }
}

#[test]
fn a_sweep_deposit_wholly_above_the_stock_is_stored() {
    // A bead whose whole movement is above the 10 mm stock top: both the stored tiles and the cache hold it.
    let bead = EditOp::Add {
        sweep: sweep_of(cut(&flat(0.4), DVec3::new(20.0, 10.0, 10.4), DVec3::new(30.0, 10.0, 10.4), PITCH)),
        params: AddParams { material: MaterialId(2), policy: AddPolicy::KeepExisting, flags: 0 },
    };
    let probe = sweep_of(cut(&flat(0.4), DVec3::new(22.0, 10.0, 10.5), DVec3::new(24.0, 10.0, 10.5), PITCH));
    for mut wp in [optimized(), block("full", SIZE, PITCH)] {
        apply(&mut wp, &bead);
        assert!(wp.sweep_overlaps(&probe, false).expect("query"), "the bead is found");
        let last = wp.op_log().len() as u64 - 1;
        assert_eq!(
            wp.z_ray_exact(125, 50).expect("ray"),
            wp.evaluate_ray_at(Axis::Z, 0, 125, 50, 0, last).expect("oracle").to_vec()
        );
    }
}
