//! Edit tests of the tri-dexel engine (plan 04 WP-12 to WP-22; M3 exit criteria on volume and determinism).
mod common;

use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::query::CollisionRequest;
use bench_workpiece::stamp::StampBody;
use bench_workpiece::tile::TileView;
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{Aabb, Axis, MaterialId, TagId};
use bench_workpiece::validate::{validate, ValidationLevel};
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, block, cut, face_and_pocket, flat};
use glam::DVec3;

fn rel_err(measured: f64, expected: f64) -> f64 {
    (measured - expected).abs() / expected
}

#[test]
fn a_block_holds_its_volume() {
    let wp = block("b", DVec3::new(20.0, 10.0, 5.0), 0.1);
    let v = wp.volume().total_mm3;
    assert!(rel_err(v, 1000.0) < 0.005, "volume {v}");
    assert!(validate(&wp, ValidationLevel::Full).ok());
}

#[test]
fn regional_volume_clips_z_and_filters_ray_columns_and_material() {
    let wp = block("regional", DVec3::splat(8.0), 1.0);
    let region = Aabb { min: DVec3::new(1.0, 2.0, -0.5), max: DVec3::new(3.0, 5.0, 2.5) };
    let volume = wp.volume_in(Some(region), Some(1));
    assert!((volume.total_mm3 - 15.0).abs() < 1e-9);
    assert_eq!(volume.by_material.len(), 1);
    assert!(wp.volume_in(Some(region), Some(2)).by_material.is_empty());
}

#[test]
fn surface_query_interpolates_and_reports_partial_samples() {
    let mut wp = block("surface", DVec3::splat(8.0), 1.0);
    apply(&mut wp, &EditOp::SubtractBox { min: DVec3::new(0.5, 0.0, 4.0), max: DVec3::new(1.5, 3.0, 8.0) });
    let mixed = wp.surface_height(1.5, 1.5, None).expect("four occupied rays");
    assert!((mixed.z_mm - 6.0).abs() < 1e-12);
    assert!(!mixed.partial);
    assert_eq!(wp.surface_height_exact(1.5, 1.5, None).unwrap(), Some(mixed));
    let lower = wp.surface_height(1.5, 1.5, Some(5.0)).expect("low side");
    assert!((lower.z_mm - 4.0).abs() < 1e-12);
    assert!(lower.partial);
    assert_eq!(wp.surface_height(1.5, 1.5, Some(3.0)), None);
    assert_eq!(wp.point_inside(DVec3::new(f64::NAN, 1.0, 1.0)), None);
}

#[test]
fn slice_uses_the_corresponding_ray_set_and_half_open_intervals() {
    let mut wp = block("slice", DVec3::splat(8.0), 1.0);
    apply(&mut wp, &EditOp::SubtractBox { min: DVec3::new(1.0, 2.0, 3.0), max: DVec3::new(4.0, 5.0, 6.0) });
    for (axis, plane, col, row) in [(Axis::X, 2.0, 3, 4), (Axis::Y, 3.0, 2, 4), (Axis::Z, 4.0, 2, 3)] {
        let slice = wp.slice(axis, plane, false, false).unwrap();
        assert_eq!((slice.width, slice.height), (9, 9));
        assert_eq!(slice.material_ids[row * 9 + col], 0);
        assert_ne!(slice.material_ids[0], 0);
        assert_eq!(wp.slice(axis, plane, false, true).unwrap(), slice);
        let smaller = wp.slice(axis, plane, true, false).unwrap();
        assert_eq!((smaller.width, smaller.height), (5, 5));
        assert_eq!(smaller.material_ids[2 * 5 + 1], 0);
        assert!(wp.slice(axis, 8.0, false, false).unwrap().material_ids.iter().all(|&id| id == 0));
    }
}

#[test]
fn body_count_splits_disconnected_columns_and_merges_a_bridge() {
    let mut wp = block("bodies", DVec3::splat(8.0), 1.0);
    assert_eq!(wp.body_count(false).unwrap(), 1);
    apply(&mut wp, &EditOp::SubtractBox { min: DVec3::new(3.0, -1.0, -1.0), max: DVec3::new(5.0, 9.0, 9.0) });
    assert_eq!(wp.body_count(false).unwrap(), 2);
    assert_eq!(wp.body_count(true).unwrap(), 2);
    apply(
        &mut wp,
        &EditOp::AddBox {
            min: DVec3::new(2.0, 3.0, 3.0),
            max: DVec3::new(6.0, 4.0, 4.0),
            material: MaterialId(1),
            tag: TagId(0),
        },
    );
    assert_eq!(wp.body_count(false).unwrap(), 1);
    let mut connected = wp;
    apply(&mut connected, &EditOp::DeleteConnectedBody { seed: DVec3::new(1.0, 1.0, 1.0) });
    assert_eq!(connected.body_count(false).unwrap(), 0);
}

#[test]
fn ray_cast_finds_both_endpoints_and_walks_oblique_columns() {
    let wp = block("ray", DVec3::splat(8.0), 1.0);
    let top = wp.ray_cast(DVec3::new(4.0, 4.0, 11.0), -DVec3::Z, 3.0).unwrap();
    assert!((top.distance - 3.0).abs() < 1e-12);
    assert_eq!(top.point, DVec3::new(4.0, 4.0, 8.0));
    assert_eq!(top.normal, DVec3::Z);
    assert!(top.exact);
    assert!(!top.inside);
    let bottom = wp.ray_cast(DVec3::new(4.0, 4.0, -1.0), DVec3::Z, 4.0).unwrap();
    assert!((bottom.distance - 1.0).abs() < 1e-12);
    assert_eq!(bottom.normal, -DVec3::Z);
    let inside = wp.ray_cast(DVec3::splat(4.0), DVec3::X, 2.0).unwrap();
    assert!(inside.inside);
    assert!(inside.distance.abs() < 1e-12);
    let origin = DVec3::new(-2.0, 4.0, 12.0);
    let direction = DVec3::new(0.75, 0.0, -1.0);
    let oblique = wp.ray_cast(origin, direction, 10.0).unwrap();
    assert!(oblique.point.abs_diff_eq(DVec3::new(1.0, 4.0, 8.0), 1e-12));
    assert!(!oblique.exact);
    assert!(wp.ray_cast(origin, direction, 4.99).is_none());
    assert!(wp.ray_cast(DVec3::new(-2.0, 4.0, 12.0), -DVec3::Z, 20.0).is_none());
}

#[test]
fn ray_query_matches_analytic_top_for_ten_thousand_seeded_hits() {
    let mut config = WorkpieceConfig::new(
        "ray-reference",
        DVec3::ZERO,
        DVec3::splat(8.0),
        0.25,
        InitialShape::Block { material: MaterialId(1) },
    );
    config.resolution_mode = ResolutionMode::Optimized;
    config.background_level = 2;
    let wp = TriDexelWorkpiece::create(config, 1).unwrap();
    let mut state = 0x4a62_d697_u32;
    let mut unit = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        f64::from(state) / f64::from(u32::MAX)
    };
    for i in 0..10_000 {
        let origin = DVec3::new(2.0 + 4.0 * unit(), 2.0 + 4.0 * unit(), 8.25 + unit());
        let direction =
            if i % 2 == 0 { -DVec3::Z } else { DVec3::new(unit() - 0.5, unit() - 0.5, -1.0).normalize() };
        let expected = (origin.z - 8.0) / -direction.z;
        let stored = wp.ray_cast(origin, direction, 10.0).unwrap();
        assert!((stored.distance - expected).abs() <= 1.0, "sample {i}, {stored:?}");
        let exact = wp.ray_cast_exact(origin, direction, 10.0).unwrap().unwrap();
        assert!((exact.distance - expected).abs() <= 1e-4, "sample {i}, {exact:?}");
        assert_eq!(exact.exact, i % 2 == 0);
    }
}

#[test]
fn collision_reports_witness_shank_and_budget() {
    let wp = block("collision", DVec3::splat(8.0), 0.25);
    let sweep = |start: f64, end: f64| {
        cut(
            &StampBody::revolved(ToolProfile::flat(2.0, 1.0, 2.0, 4.0)),
            DVec3::new(4.0, 4.0, start),
            DVec3::new(4.0, 4.0, end),
            0.25,
        )
    };
    let as_sweep = |op: EditOp| {
        let EditOp::Subtract { sweep } = op else { panic!("test cut") };
        sweep
    };
    let mut request = CollisionRequest {
        sweep: as_sweep(sweep(8.0, 8.0)),
        cutting_only_flutes: false,
        ignore_flutes: false,
        max_stamps: 100,
    };
    assert!(!wp.tool_collision(&request).unwrap().hit);
    request.sweep = as_sweep(sweep(7.8, 7.8));
    let result = wp.tool_collision(&request).unwrap();
    assert!(result.hit && !result.partial);
    assert_eq!(result.overlapping_material, Some(1));
    assert!(result.first_hit.unwrap().z < 8.0);
    request.ignore_flutes = true;
    assert!(!wp.tool_collision(&request).unwrap().hit);
    request.sweep = as_sweep(sweep(6.5, 6.5));
    assert!(wp.tool_collision(&request).unwrap().hit);
    request.sweep = as_sweep(sweep(10.0, 6.5));
    request.max_stamps = 2;
    let result = wp.tool_collision(&request).unwrap();
    assert!(!result.hit && result.partial);
    assert_eq!(result.stamps_checked, 2);
}

#[test]
fn face_mill_and_pocket_volume_is_within_half_a_percent() {
    let pitch = 0.1;
    let mut wp = block("fp", DVec3::new(40.0, 40.0, 20.0), pitch);
    let before = wp.volume().total_mm3;
    let (ops, expected) = face_and_pocket(pitch);
    let mut reported = 0.0;
    for op in &ops {
        reported += apply(&mut wp, op).removed_volume_mm3;
    }
    let removed = before - wp.volume().total_mm3;
    assert!(rel_err(removed, expected) < 0.005, "removed {removed}, expected {expected}");
    assert!(rel_err(reported, removed) < 1e-6, "reported {reported}, measured {removed}");
    let report = validate(&wp, ValidationLevel::Full);
    assert!(report.ok(), "{report:?}");
}

#[test]
fn edits_are_deterministic_across_thread_counts_and_replays() {
    let pitch = 0.2;
    let (ops, _) = face_and_pocket(pitch);
    let run = |threads: usize| {
        let mut wp = block("det", DVec3::new(40.0, 40.0, 20.0), pitch);
        wp.set_threads(threads).expect("pool");
        for op in &ops {
            apply(&mut wp, op);
        }
        wp
    };
    let one = run(1);
    let eight = run(8);
    assert_eq!(one.checksum(), eight.checksum());
    assert_eq!(one.checksum(), run(8).checksum());
    assert_eq!(one.checksum(), run(16).checksum());
    let mut batch = block("det", DVec3::new(40.0, 40.0, 20.0), pitch);
    batch.apply_batch(&ops, SimTime(0), &ChangeSource::User).expect("batch");
    assert_eq!(one.checksum(), batch.checksum());
}

#[test]
fn stored_rays_match_the_op_log_oracle() {
    let pitch = 0.2;
    let mut wp = block("oracle", DVec3::new(40.0, 40.0, 20.0), pitch);
    let (ops, _) = face_and_pocket(pitch);
    for op in &ops {
        apply(&mut wp, op);
    }
    let dims = *wp.dims();
    let last = wp.op_log().len();
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let (na, nb) = dims.ray_counts(axis, 0);
        for (a, b) in [(0, 0), (na / 2, nb / 2), (na / 3, nb - 1), (na - 1, nb / 4), (17, 29)] {
            for w in 0..dims.layers(axis) {
                let (id, index) = dims.tile_of_ray(axis, 0, a, b, w);
                let stored: Vec<_> =
                    wp.tile(&id).and_then(|t| t.ray(index)).map(<[_]>::to_vec).unwrap_or_default();
                let oracle = wp.evaluate_ray(axis, a, b, w, last);
                assert_eq!(stored.as_slice(), oracle.as_slice(), "{axis:?} ray ({a}, {b}) layer {w}");
            }
        }
    }
}

#[test]
fn every_tool_shape_removes_close_to_its_analytic_volume() {
    let pitch = 0.1;
    let plunge = |body: StampBody, depth: f64| {
        let mut wp = block("t", DVec3::new(20.0, 20.0, 20.0), pitch);
        let report = apply(
            &mut wp,
            &cut(&body, DVec3::new(10.0, 10.0, 25.0), DVec3::new(10.0, 10.0, 20.0 - depth), pitch),
        );
        report.removed_volume_mm3
    };
    let pi = std::f64::consts::PI;
    // Flat 6 mm, 4 mm deep: a cylinder.
    let v = plunge(flat(6.0), 4.0);
    assert!(rel_err(v, pi * 9.0 * 4.0) < 0.01, "flat {v}");
    // Ball 6 mm, 4 mm deep: hemisphere plus a 1 mm cylinder.
    let v = plunge(StampBody::revolved(ToolProfile::ball(6.0, 20.0, 6.0, 50.0, 0.001)), 4.0);
    assert!(rel_err(v, 2.0 / 3.0 * pi * 27.0 + pi * 9.0) < 0.01, "ball {v}");
    // 90 degree V-bit 10 mm, 3 mm deep: a cone of radius 3.
    let v = plunge(StampBody::revolved(ToolProfile::cone(90.0, 10.0, 0.0, 50.0)), 3.0);
    assert!(rel_err(v, pi * 9.0 * 3.0 / 3.0) < 0.02, "v-bit {v}");
    // Drill 6 mm, 118 degree point, 5 mm deep: cone point plus cylinder.
    let cone_h = 3.0 / (59.0f64.to_radians()).tan();
    let v = plunge(StampBody::revolved(ToolProfile::drill(6.0, 118.0, 20.0, 50.0)), 5.0);
    assert!(rel_err(v, pi * 9.0 * (5.0 - cone_h) + pi * 9.0 * cone_h / 3.0) < 0.01, "drill {v}");
    // Bull nose 10 mm, corner 2 mm, 4 mm deep: a cylinder of radius 5 minus the rounded corner ring.
    let v = plunge(StampBody::revolved(ToolProfile::bull_nose(10.0, 2.0, 20.0, 10.0, 50.0, 0.001)), 4.0);
    let expected = pi * 25.0 * 4.0 - corner_ring(5.0, 2.0);
    assert!(rel_err(v, expected) < 0.01, "bull nose {v} vs {expected}");
}

/// Volume a rounded corner of radius `rc` takes off a cylinder of radius `r` (Pappus): the region between the
/// quarter circle and its square has area `rc^2 (1 - pi / 4)` and its centroid lies `rc (10 - 3 pi) / (12 - 3 pi)`
/// inward from the square's outer corner, at radius `r - that`.
fn corner_ring(r: f64, rc: f64) -> f64 {
    let pi = std::f64::consts::PI;
    let area = rc * rc * (1.0 - pi / 4.0);
    let inward = rc * (10.0 - 3.0 * pi) / (12.0 - 3.0 * pi);
    2.0 * pi * (r - inward) * area
}

#[test]
fn box_edits_and_resets_follow_the_half_open_rule() {
    let mut wp = block("box", DVec3::new(10.0, 10.0, 10.0), 0.5);
    let before = wp.volume().total_mm3;
    apply(&mut wp, &EditOp::SubtractBox { min: DVec3::new(2.0, 2.0, 5.0), max: DVec3::new(6.0, 6.0, 11.0) });
    let removed = before - wp.volume().total_mm3;
    assert!(rel_err(removed, 80.0) < 0.02, "removed {removed}");
    let reset = EditOp::Reset { shape: wp.config().initial.clone() };
    apply(&mut wp, &reset);
    assert!((wp.volume().total_mm3 - before).abs() < 1e-9, "reset restores the block");
    assert!(validate(&wp, ValidationLevel::Full).ok());
}

#[test]
fn flood_limit_leaves_the_workpiece_unchanged() {
    let mut cfg = WorkpieceConfig::new(
        "flood-cap",
        DVec3::ZERO,
        DVec3::splat(8.0),
        1.0,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.max_flood_nodes = 1;
    let mut wp = TriDexelWorkpiece::create(cfg, 1).unwrap();
    let (version, checksum) = (wp.version(), wp.checksum());
    let err = wp
        .apply(&EditOp::DeleteConnectedBody { seed: DVec3::splat(5.0) }, SimTime(0), &ChangeSource::User)
        .expect_err("stock exceeds the flood cap");
    assert_eq!(err.code(), "WP_FLOOD_LIMIT");
    assert_eq!((wp.version(), wp.checksum()), (version, checksum), "a refused op changes nothing");
}

#[test]
fn flood_removes_one_body_and_replays_the_resolved_edit() {
    let mut wp = block("flood", DVec3::splat(8.0), 1.0);
    let split = EditOp::SubtractBox { min: DVec3::new(3.0, -1.0, -1.0), max: DVec3::new(5.0, 9.0, 9.0) };
    apply(&mut wp, &split);
    let report = apply(&mut wp, &EditOp::DeleteConnectedBody { seed: DVec3::new(1.0, 4.0, 4.0) });
    assert!(!report.partial);
    assert_eq!(wp.body_count(false).unwrap(), 1);
    assert_eq!(wp.point_inside(DVec3::new(1.0, 4.0, 4.0)), None);
    assert_eq!(wp.point_inside(DVec3::new(6.0, 4.0, 4.0)), Some(1));
    let resolved = wp.op_log().op(report.op_index).unwrap();
    assert!(matches!(*resolved, EditOp::SubtractBoxes { .. }));
    let mut replay = block("flood", DVec3::splat(8.0), 1.0);
    apply(&mut replay, &split);
    apply(&mut replay, &resolved);
    assert_eq!(wp.checksum(), replay.checksum());
    assert!(wp.z_ray_exact(1, 4).unwrap().is_empty());
}

#[test]
fn sweep_overlap_query_sees_material_and_cavities() {
    let pitch = 0.2;
    let mut wp = block("ov", DVec3::new(20.0, 20.0, 10.0), pitch);
    let tool = flat(4.0);
    let sweep = |a: DVec3, b: DVec3| match cut(&tool, a, b, pitch) {
        EditOp::Subtract { sweep } => sweep,
        _ => unreachable!(),
    };
    let above = sweep(DVec3::new(2.0, 2.0, 12.0), DVec3::new(18.0, 18.0, 12.0));
    assert!(!wp.sweep_overlaps(&above, false).expect("query"));
    let through = sweep(DVec3::new(-5.0, 10.0, 8.0), DVec3::new(25.0, 10.0, 8.0));
    assert!(wp.sweep_overlaps(&through, true).expect("query"));
    let checksum = wp.checksum();
    assert!(wp.sweep_overlaps(&through, false).expect("query"));
    assert_eq!(wp.checksum(), checksum, "the query is read-only");
    // Cut a 6 mm wide channel at z 6; a 4 mm tool inside it touches nothing.
    apply(&mut wp, &cut(&flat(6.0), DVec3::new(-5.0, 10.05, 6.05), DVec3::new(25.0, 10.05, 6.05), pitch));
    let inside = sweep(DVec3::new(2.0, 10.05, 6.5), DVec3::new(18.0, 10.05, 6.5));
    assert!(!wp.sweep_overlaps(&inside, true).expect("query"));
    let lower = sweep(DVec3::new(2.0, 10.05, 5.5), DVec3::new(18.0, 10.05, 5.5));
    assert!(wp.sweep_overlaps(&lower, true).expect("query"));
}

#[test]
fn a_level_sweep_keeps_both_walls_on_lattice_lines_half_open() {
    // A 6 mm flat end mill along X at y = 4: its sides lie exactly on the rays at y = 1.0 and y = 7.0. Stamps
    // spaced along the path left scallops there (the wall row lost); the exact swept segment cuts the lower
    // wall's ray ([min, max) rule) and keeps the upper one, at every x along the slot.
    let pitch = 0.1;
    let mut wp = block("sw", DVec3::new(20.0, 10.0, 5.0), pitch);
    let report =
        apply(&mut wp, &cut(&flat(6.0), DVec3::new(-5.0, 4.0, 4.0), DVec3::new(25.0, 4.0, 4.0), pitch));
    for x in [0.1, 3.3, 10.0, 19.9] {
        assert_eq!(wp.height_at(x, 1.0), Some(4.0), "lower wall ray at x = {x}");
        assert_eq!(wp.height_at(x, 7.0), Some(5.0), "upper wall ray at x = {x}");
    }
    let expected = 20.0 * 6.0 * 1.0;
    assert!(rel_err(report.removed_volume_mm3, expected) < 0.002, "removed {}", report.removed_volume_mm3);
}

#[test]
fn every_stored_ray_matches_the_oracle_after_level_sweeps_and_stamps() {
    // Covers the per-column reuse of level-ray ranges through cylinders (`level_cylinder`) and the material
    // cull of subtractions: every ray of the three sets equals the op-log oracle.
    let pitch = 0.2;
    let mut wp = block("all", DVec3::new(8.0, 8.0, 4.0), pitch);
    let ball = StampBody::revolved(ToolProfile::ball(3.0, 10.0, 3.0, 30.0, 0.01));
    for op in [
        cut(&flat(6.0), DVec3::new(-4.0, 4.0, 3.0), DVec3::new(12.0, 4.0, 3.0), pitch),
        cut(&flat(2.0), DVec3::new(2.0, 1.0, 2.0), DVec3::new(2.0, 7.0, 2.0), pitch),
        cut(&ball, DVec3::new(6.0, 6.0, 2.5), DVec3::new(6.0, 6.0, 2.5), pitch),
    ] {
        apply(&mut wp, &op);
    }
    let dims = *wp.dims();
    let last = wp.op_log().len();
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let (na, nb) = dims.ray_counts(axis, 0);
        for a in 0..na {
            for b in 0..nb {
                for w in 0..dims.layers(axis) {
                    let (id, index) = dims.tile_of_ray(axis, 0, a, b, w);
                    let stored: Vec<_> =
                        wp.tile(&id).and_then(|t| t.ray(index)).map(<[_]>::to_vec).unwrap_or_default();
                    assert_eq!(
                        stored.as_slice(),
                        wp.evaluate_ray(axis, a, b, w, last).as_slice(),
                        "{axis:?} ray ({a}, {b})"
                    );
                }
            }
        }
    }
}

/// The one-pass subtraction of the stamp path equals copying the ray and calling `subtract_range` per cut,
/// bit for bit (bounds, flags, dropped short pieces), on random rays and overlapping, touching and tiny cuts.
#[test]
fn one_pass_subtraction_equals_repeated_subtract_range() {
    use bench_workpiece::ray_ops::{subtract_range, subtract_sorted_into};
    use bench_workpiece::types::{flags, Interval, IntervalBuf};
    let mut seed = 0x0dd_ba11_u64;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % u64::from(n)) as u32
    };
    let mut out = IntervalBuf::new();
    for case in 0..20_000 {
        // Coordinates on a 1/64 mm grid so ties (touching cuts, cuts on interval bounds) are frequent.
        let mut ray = IntervalBuf::new();
        let mut at = next(64);
        for _ in 0..next(5) {
            let len = 1 + next(256);
            let fl =
                [0, flags::LO_STOCK_FACE, flags::HI_STOCK_FACE, flags::LO_STOCK_FACE | flags::HI_STOCK_FACE]
                    [next(4) as usize];
            ray.push(Interval::new(at as f32 / 64.0, (at + len) as f32 / 64.0, 1 + next(3) as u8, 0, fl));
            at += len + next(64);
        }
        let mut cuts: Vec<(f32, f32)> = (0..next(5))
            .map(|_| {
                let a = next(at + 64);
                (a as f32 / 64.0, (a + next(128)) as f32 / 64.0)
            })
            .collect();
        cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut expected = ray.clone();
        for &(a, b) in &cuts {
            subtract_range(&mut expected, a, b);
        }
        let touched = subtract_sorted_into(&ray, &cuts, &mut out);
        let same =
            |x: &[Interval], y: &[Interval]| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.bits_eq(q));
        assert!(same(&out, &expected), "case {case}: {ray:?} minus {cuts:?}: {out:?} vs {expected:?}");
        assert!(touched || same(&ray, &expected), "case {case}: a change must report a touch");
        if !touched {
            assert!(same(&out, &ray), "case {case}: untouched ray copied");
        }
    }
}

#[test]
fn full_validation_passes_on_a_milled_reference_part() {
    let pitch = 0.1;
    let mut wp = block("validation-reference", DVec3::new(100.0, 100.0, 30.0), pitch);
    let cutter = flat(10.0);
    for (y, height) in [(25.0, 29.0), (50.0, 27.0), (75.0, 26.0)] {
        let start = DVec3::new(10.0, y, height);
        let end = DVec3::new(90.0, y, height);
        apply(&mut wp, &cut(&cutter, start, end, pitch));
    }
    let report = validate(&wp, ValidationLevel::Full);
    assert!(report.nodes_checked >= 1_000_000, "{report:?}");
    let disagreement_rate =
        (report.disagreements + report.quantization_disagreements) as f64 / report.nodes_checked as f64;
    assert!(report.ok() && disagreement_rate < 1e-4, "{report:?}, rate {disagreement_rate:e}");
}
