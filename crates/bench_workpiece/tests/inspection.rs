//! Read-only inspection queries (plan improve-6 sections 2 and 3) on the asymmetric acceptance specimen: a
//! 30 x 20 x 10 mm block at a nonzero origin with a blind pocket to Z = 4, a through hole in another corner and
//! an overhanging deposit of a second material above a notch at the far end. The features are placed so a
//! mirrored or transposed section is recognisable.
#![allow(clippy::float_cmp, clippy::needless_pass_by_value)] // exact copies; owned ops read like the engine API
use bench_types::SimTime;
use bench_workpiece::engine::inspection::{
    clamp_inside, material_at, section_stride, InspectError, InspectQuality, InspectSource, SectionGrid,
};
use bench_workpiece::inspection_wire::{decode_sbib, encode_sbib, MeshArrays};
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::resolution::op_log::OpLogConfig;
use bench_workpiece::types::{Axis, Interval, MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;

const ORIGIN: DVec3 = DVec3::new(5.0, -3.0, 2.0);
const SIZE: DVec3 = DVec3::new(30.0, 20.0, 10.0);
const PITCH: f64 = 0.1;
const NEVER: fn() -> bool = || false;

fn stock(mode: ResolutionMode) -> TriDexelWorkpiece {
    let mut cfg = WorkpieceConfig::new(
        "specimen",
        ORIGIN,
        ORIGIN + SIZE,
        PITCH,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = mode;
    if mode == ResolutionMode::Optimized {
        cfg.background_level = 3;
    }
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn local(x: f64, y: f64, z: f64) -> DVec3 {
    ORIGIN + DVec3::new(x, y, z)
}

fn apply(wp: &mut TriDexelWorkpiece, op: EditOp) {
    wp.apply(&op, SimTime(0), &ChangeSource::Process("test".into())).expect("edit");
}

/// Pocket 10 x 6 mm down to Z = 4, through hole, notch and a material-2 overhang above it.
fn machine(wp: &mut TriDexelWorkpiece) {
    apply(wp, EditOp::SubtractBox { min: local(4.0, 4.0, 4.0), max: local(14.0, 10.0, 10.5) });
    apply(wp, EditOp::SubtractBox { min: local(22.0, 13.0, -1.0), max: local(26.0, 17.0, 11.0) });
    apply(wp, EditOp::SubtractBox { min: local(25.0, 1.0, -1.0), max: local(31.0, 6.0, 11.0) });
    apply(
        wp,
        EditOp::AddBox {
            min: local(25.0, 1.0, 7.0),
            max: local(30.0, 6.0, 10.0),
            material: MaterialId(2),
            tag: TagId(1),
        },
    );
}

fn specimen(mode: ResolutionMode) -> TriDexelWorkpiece {
    let mut wp = stock(mode);
    machine(&mut wp);
    wp
}

fn section(wp: &TriDexelWorkpiece, axis: Axis, local_mm: f64, source: InspectSource) -> SectionGrid {
    let along = match axis {
        Axis::X => ORIGIN.x,
        Axis::Y => ORIGIN.y,
        Axis::Z => ORIGIN.z,
    } + local_mm;
    wp.section(axis, along, source, InspectQuality::Settled, &NEVER).expect("section")
}

/// The material at part-frame point `p` read from the grid by the client's own conversion.
fn at(grid: &SectionGrid, p: DVec3) -> u8 {
    let rel = p - grid.first_center;
    let column = (rel.dot(grid.step_u) / grid.step_u.length_squared()).round();
    let row = (rel.dot(grid.step_v) / grid.step_v.length_squared()).round();
    assert!(column >= 0.0 && row >= 0.0, "point {p} lies before the first sample");
    grid.material_ids[row as usize * grid.width as usize + column as usize]
}

#[test]
fn an_inspection_snapshot_keeps_its_tiles_and_operation_cutoff_after_live_edits() {
    for mode in [ResolutionMode::Full, ResolutionMode::Optimized] {
        let mut live = stock(mode);
        let old = live.inspection_snapshot(true).expect("snapshot");
        let before = section(&old, Axis::Z, 7.5, InspectSource::Current);
        machine(&mut live);
        let captured = section(&old, Axis::Z, 7.5, InspectSource::Current);
        let latest = section(&live, Axis::Z, 7.5, InspectSource::Current);
        assert_eq!(before.cutoff, captured.cutoff);
        assert_eq!(before.material_ids, captured.material_ids);
        assert_ne!(captured.cutoff, latest.cutoff);
        assert_eq!(at(&captured, local(9.0, 7.0, 7.5)), 1);
        assert_eq!(at(&latest, local(9.0, 7.0, 7.5)), 0);
    }
}

#[test]
fn horizontal_sections_show_pocket_hole_and_overhang_in_place() {
    let wp = specimen(ResolutionMode::Full);
    let low = section(&wp, Axis::Z, 2.0, InspectSource::Current);
    assert_eq!(at(&low, local(9.0, 7.0, 2.0)), 1, "below the pocket floor is solid");
    assert_eq!(at(&low, local(24.0, 15.0, 2.0)), 0, "the through hole is air");
    assert_eq!(at(&low, local(27.0, 3.0, 2.0)), 0, "under the overhang is air");
    assert_eq!(at(&low, local(2.0, 17.0, 2.0)), 1);
    let high = section(&wp, Axis::Z, 7.5, InspectSource::Current);
    assert_eq!(at(&high, local(9.0, 7.0, 7.5)), 0, "the pocket is air");
    assert_eq!(at(&high, local(24.0, 15.0, 7.5)), 0);
    assert_eq!(at(&high, local(27.0, 3.0, 7.5)), 2, "the deposit is the second material");
    assert!((high.coordinate_mm - (ORIGIN.z + 7.5)).abs() < 1e-6);
    // Every sample lies on the labelled plane.
    let last = high.first_center
        + high.step_u * f64::from(high.width - 1)
        + high.step_v * f64::from(high.height - 1);
    assert!(
        (last.z - high.coordinate_mm).abs() < 1e-9 && (high.first_center.z - high.coordinate_mm).abs() < 1e-9
    );
}

#[test]
fn vertical_sections_show_the_four_millimetre_floor_and_the_overhang() {
    let wp = specimen(ResolutionMode::Full);
    let through_pocket = section(&wp, Axis::X, 9.0, InspectSource::Current);
    // Walk up the pocket centre: solid strictly below Z = 4, air from 4 to the top.
    let spacing = through_pocket.spacing_mm;
    let solid: Vec<f64> = (0..100)
        .map(|i| f64::from(i) * 0.1 + 0.05)
        .filter(|z| at(&through_pocket, local(9.0, 7.0, *z)) == 1)
        .collect();
    let floor_top = solid.iter().copied().fold(0.0, f64::max);
    assert!((floor_top + 0.05 - 4.0).abs() <= spacing + 1e-9, "floor ends at {floor_top}");
    assert_eq!(at(&through_pocket, local(9.0, 2.0, 8.0)), 1, "beside the pocket is solid");
    let through_overhang = section(&wp, Axis::Y, 3.0, InspectSource::Current);
    assert_eq!(at(&through_overhang, local(27.0, 3.0, 8.5)), 2, "solid upper interval");
    assert_eq!(at(&through_overhang, local(27.0, 3.0, 3.0)), 0, "air beneath it");
    assert_eq!(at(&through_overhang, local(9.0, 3.0, 8.5)), 1, "outside the pocket's Y range");
}

#[test]
fn baseline_shows_the_starting_stock_without_later_edits() {
    let wp = specimen(ResolutionMode::Full);
    let before = section(&wp, Axis::Z, 7.5, InspectSource::Baseline);
    for p in [local(9.0, 7.0, 7.5), local(24.0, 15.0, 7.5), local(27.0, 3.0, 7.5)] {
        assert_eq!(at(&before, p), 1, "{p} was solid starting stock");
    }
    assert_eq!(before.cutoff.cutoff_op, before.cutoff.reset_op);
    let now = section(&wp, Axis::Z, 7.5, InspectSource::Current);
    assert_eq!(now.cutoff.reset_op, 0);
    assert_eq!(now.cutoff.cutoff_op, 4);
}

#[test]
fn an_imported_part_is_its_own_starting_stock_across_checkpoints() {
    let saved = bench_workpiece::export::encode_sbwp(&specimen(ResolutionMode::Full));
    let mut wp = bench_workpiece::export::decode_sbwp(&saved, 2).expect("import");
    wp.mark_imported();
    apply(&mut wp, EditOp::SubtractBox { min: local(25.0, 1.0, 8.0), max: local(30.0, 6.0, 11.0) });
    let deposit = local(27.0, 3.0, 9.0);
    let pocket = local(9.0, 7.0, 9.0);
    let check = |wp: &TriDexelWorkpiece, label: &str| {
        let before = section(wp, Axis::Z, 9.0, InspectSource::Baseline);
        assert_eq!(at(&before, deposit), 2, "{label}: the imported deposit is starting stock");
        assert_eq!(at(&before, pocket), 0, "{label}: the imported pocket is starting stock");
        assert_eq!(before.cutoff.reset_op, 4, "{label}: the import point, not the first reset");
        let now = section(wp, Axis::Z, 9.0, InspectSource::Current);
        assert_eq!(at(&now, deposit), 0, "{label}: the cut after the import");
        assert_eq!(now.cutoff.cutoff_op, 5);
    };
    check(&wp, "imported");
    let restored = TriDexelWorkpiece::from_state(&wp.save_state().expect("save")).expect("restore");
    check(&restored, "restored");
    let shape = wp.config().initial.clone();
    apply(&mut wp, EditOp::Reset { shape });
    let fresh = section(&wp, Axis::Z, 9.0, InspectSource::Baseline);
    assert_eq!(fresh.cutoff.reset_op, 6, "a new reset after the import starts a new starting stock");
}

#[test]
fn optimized_settled_sections_equal_full_resolution_and_preview_is_labelled() {
    let full = specimen(ResolutionMode::Full);
    let optimized = specimen(ResolutionMode::Optimized);
    for axis in Axis::ALL {
        let a = section(&full, axis, 7.5, InspectSource::Current);
        let b = section(&optimized, axis, 7.5, InspectSource::Current);
        assert_eq!(a.material_ids, b.material_ids, "{axis:?} settled sections differ across modes");
        assert!(b.exact);
    }
    let preview = optimized
        .section(Axis::Z, ORIGIN.z + 7.5, InspectSource::Current, InspectQuality::Preview, &NEVER)
        .expect("preview");
    assert!(preview.width <= 256 && preview.height <= 256);
    assert_eq!(preview.stride, 2);
}

#[test]
fn stride_and_upper_boundary_follow_the_plan_numbers() {
    assert_eq!(section_stride(3001, 1501, 256).unwrap(), 16);
    assert_eq!(section_stride(3001, 1501, 1024).unwrap(), 4);
    assert_eq!((3001_u32.div_ceil(16), 1501_u32.div_ceil(16)), (188, 94));
    assert_eq!((3001_u32.div_ceil(4), 1501_u32.div_ceil(4)), (751, 376));
    assert_eq!(section_stride(1, 1, 256).unwrap(), 1);
    let inside = clamp_inside(10.0, 10.0);
    assert!(inside < 10.0 && inside > 9.9999);
    assert_eq!(clamp_inside(-3.0, 10.0), 0.0);
    let wp = specimen(ResolutionMode::Full);
    let top = section(&wp, Axis::Z, 10.0, InspectSource::Current);
    assert!(top.coordinate_mm < ORIGIN.z + 10.0);
    assert_eq!(at(&top, local(2.0, 17.0, 10.0)), 1, "the top face is still inside the solid");
}

#[test]
fn adjacent_materials_keep_the_half_open_rule() {
    let ray = [Interval::new(2.0, 5.0, 1, 0, 0), Interval::new(5.0, 8.0, 2, 0, 0)];
    assert_eq!(material_at(&ray, 2.0), 1);
    assert_eq!(material_at(&ray, 4.999), 1);
    assert_eq!(material_at(&ray, 5.0), 2);
    assert_eq!(material_at(&ray, 8.0), 0);
    assert_eq!(material_at(&ray, 1.999), 0);
}

#[test]
fn empty_reset_is_an_empty_measurement_and_a_dropped_log_is_unavailable() {
    let mut wp = specimen(ResolutionMode::Full);
    apply(&mut wp, EditOp::Reset { shape: InitialShape::Empty });
    let empty = section(&wp, Axis::Z, 5.0, InspectSource::Baseline);
    assert!(empty.material_ids.iter().all(|&m| m == 0));
    assert_eq!(empty.cutoff.reset_op, 5);

    // Ops are dropped a whole sealed chunk at a time, once spilled chunks pass the disk cap.
    let spill = std::env::temp_dir().join(format!("inspection-oplog-{}", std::process::id()));
    let mut truncated = stock(ResolutionMode::Full);
    truncated.set_op_log_config(OpLogConfig {
        memory_cap_bytes: 1,
        disk_cap_bytes: 0,
        spill_dir: Some(spill.clone()),
    });
    machine(&mut truncated);
    for _ in 0..bench_workpiece::resolution::op_log::CHUNK_OPS {
        apply(
            &mut truncated,
            EditOp::SubtractBox { min: local(0.0, 0.0, 9.96), max: local(0.04, 0.04, 10.0) },
        );
    }
    let _ = std::fs::remove_dir_all(&spill);
    assert!(truncated.op_log().truncated_before().is_some());
    let result =
        truncated.section(Axis::Z, ORIGIN.z + 5.0, InspectSource::Baseline, InspectQuality::Settled, &NEVER);
    assert!(matches!(result, Err(InspectError::HistoryUnavailable(_))), "got {result:?}");
    assert_eq!(result.unwrap_err().code(), "INSPECT_BASELINE_UNAVAILABLE");
    // The current part is still readable from its full-resolution tiles.
    let current = section(&truncated, Axis::Z, 7.5, InspectSource::Current);
    assert_eq!(at(&current, local(9.0, 7.0, 7.5)), 0);

    let cell = truncated.dims().cell_of_point(local(9.0, 7.0, 7.5));
    truncated.set_cell_level_now(cell, 1, SimTime(0)).expect("coarsen committed rays");
    let preview =
        truncated.section(Axis::Z, ORIGIN.z + 7.5, InspectSource::Current, InspectQuality::Preview, &NEVER);
    assert!(!preview.expect("committed coarse preview").exact);
    let settled =
        truncated.section(Axis::Z, ORIGIN.z + 7.5, InspectSource::Current, InspectQuality::Settled, &NEVER);
    assert!(matches!(settled, Err(InspectError::HistoryUnavailable(_))));
}

#[test]
fn cancellation_stops_between_rows() {
    let wp = specimen(ResolutionMode::Full);
    let result =
        wp.section(Axis::Z, ORIGIN.z + 5.0, InspectSource::Current, InspectQuality::Settled, &|| true);
    assert!(matches!(result, Err(InspectError::Cancelled)));
}

#[test]
fn a_section_over_the_memory_limit_is_refused_and_the_stock_stays_usable() {
    let mut cfg = WorkpieceConfig::new(
        "limited",
        ORIGIN,
        ORIGIN + SIZE,
        PITCH,
        InitialShape::Block { material: MaterialId(1) },
    );
    // 300 x 200 samples at 0.1 mm need 60,000 bytes; the 200 x 100 of an X section need 20,000.
    cfg.max_memory_bytes = 50_000;
    let wp = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    let before = wp.checksum();
    for source in [InspectSource::Current, InspectSource::Baseline] {
        let refused = wp.section(Axis::Z, ORIGIN.z + 5.0, source, InspectQuality::Settled, &NEVER);
        assert_eq!(refused.expect_err("over the limit").code(), "INSPECT_BUDGET_EXCEEDED");
    }
    let smaller =
        wp.section(Axis::X, ORIGIN.x + 5.0, InspectSource::Current, InspectQuality::Settled, &NEVER);
    assert!(smaller.is_ok(), "{smaller:?}");
    assert_eq!(wp.checksum(), before);
}

#[test]
fn classification_compares_starting_stock_and_current_material() {
    let wp = specimen(ResolutionMode::Full);
    let cutoff = wp.inspection_cutoff().unwrap();
    let points = [
        local(9.0, 7.0, 7.0),
        local(27.0, 3.0, 8.0),
        local(24.0, 15.0, 5.0),
        local(2.0, 2.0, 2.0),
        local(27.0, 3.0, 3.0),
        local(40.0, 2.0, 2.0),
    ];
    let classes = wp.classify_points(&points, cutoff, &NEVER).unwrap();
    assert_eq!(classes, vec![[1, 0], [1, 2], [1, 0], [1, 1], [1, 0], [0, 0]]);
}

#[test]
fn baseline_mesh_is_the_reset_shape_and_ignores_later_cuts() {
    let untouched = stock(ResolutionMode::Full);
    let machined = specimen(ResolutionMode::Full);
    let a = untouched.baseline_mesh(&NEVER).unwrap();
    let b = machined.baseline_mesh(&NEVER).unwrap();
    assert_eq!(a.mesh.positions.len(), b.mesh.positions.len());
    assert_eq!(a.mesh.indices, b.mesh.indices);
    assert!(b.level >= 0 && b.spacing_mm >= PITCH);
    let arrays = MeshArrays::from_surface(&b.mesh, [0.0; 3]);
    let (lo, hi) = arrays.positions.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
        ([0, 1, 2].map(|i| lo[i].min(p[i])), [0, 1, 2].map(|i| hi[i].max(p[i])))
    });
    for i in 0..3 {
        let (min, max) = (ORIGIN[i], (ORIGIN + SIZE)[i]);
        assert!((f64::from(lo[i]) - min).abs() <= b.spacing_mm, "axis {i} min {}", lo[i]);
        assert!((f64::from(hi[i]) - max).abs() <= b.spacing_mm, "axis {i} max {}", hi[i]);
    }
}

#[test]
fn inspection_never_changes_the_workpiece() {
    let wp = specimen(ResolutionMode::Optimized);
    let (version, checksum, ops) = (wp.version(), wp.checksum(), wp.op_log().len());
    for axis in Axis::ALL {
        for source in [InspectSource::Current, InspectSource::Baseline] {
            for quality in [InspectQuality::Preview, InspectQuality::Settled] {
                wp.section(axis, ORIGIN.z + 5.0, source, quality, &NEVER).unwrap();
            }
        }
    }
    wp.baseline_mesh(&NEVER).unwrap();
    wp.classify_points(&[local(1.0, 1.0, 1.0)], wp.inspection_cutoff().unwrap(), &NEVER).unwrap();
    assert_eq!((wp.version(), wp.checksum(), wp.op_log().len()), (version, checksum, ops));
}

#[test]
fn sbib_round_trips_and_rejects_malformed_bodies() {
    let arrays = MeshArrays {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.5]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        materials: vec![1, 1, 2],
        indices: vec![0, 1, 2],
    };
    // Odd metadata length: the arrays start unaligned.
    let meta = r#"{"vertex_count":3,"index_count":3,"x":1 }"#;
    assert_eq!(meta.len() % 2, 1);
    let body = encode_sbib(meta, &arrays).unwrap();
    let (decoded_meta, decoded) = decode_sbib(&body).unwrap();
    assert_eq!(decoded, arrays);
    assert_eq!(decoded_meta["x"], 1);
    assert!(decode_sbib(&body[..body.len() - 1]).is_err(), "truncated");
    let mut trailing = body.clone();
    trailing.push(0);
    assert!(decode_sbib(&trailing).is_err(), "trailing byte");
    let mut bad_index = body.clone();
    let last = bad_index.len() - 4;
    bad_index[last..].copy_from_slice(&7_u32.to_le_bytes());
    assert!(decode_sbib(&bad_index).is_err(), "index outside vertices");
    let mut nan = body.clone();
    nan[12 + meta.len()..12 + meta.len() + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode_sbib(&nan).is_err(), "non-finite vertex");
    assert!(decode_sbib(b"SBIB\x02\0\0\0\0\0\0\0").is_err(), "unknown format");
    let huge = r#"{"vertex_count":4000000000,"index_count":0}"#;
    let mut lying = b"SBIB\x01\0\0\0".to_vec();
    lying.extend_from_slice(&(huge.len() as u32).to_le_bytes());
    lying.extend_from_slice(huge.as_bytes());
    assert!(decode_sbib(&lying).is_err(), "counts larger than the body");
}

/// Plan "Combined acceptance specimen", volume exercise: a 6000 mm³ axis-aligned block, one ideal 10 x 6 x 6 mm
/// removal and a disjoint 20 mm³ addition into the cavity. The engine's own reports are the totals the bench
/// publishes; they must match the ideal values within the lattice's discretization and the measured volume.
#[test]
fn volume_totals_follow_the_ideal_removal_and_addition() {
    let mut wp = stock(ResolutionMode::Full);
    assert!((wp.volume().total_mm3 - 6000.0).abs() < 1e-6);
    let source = ChangeSource::Process("test".into());
    let cut = EditOp::SubtractBox { min: local(4.0, 4.0, 4.0), max: local(14.0, 10.0, 10.5) };
    let removed = wp.apply(&cut, SimTime(0), &source).expect("cut").removed_volume_mm3;
    let fill = EditOp::AddBox {
        min: local(5.0, 5.0, 4.0),
        max: local(7.0, 7.0, 9.0),
        material: MaterialId(2),
        tag: TagId(1),
    };
    let added = wp.apply(&fill, SimTime(1), &source).expect("fill").added_volume_mm3;
    // Faces lie on pitch multiples, so the discretized removal and addition are exact up to rounding.
    assert!((removed - 360.0).abs() < 0.5, "removed {removed}");
    assert!((added - 20.0).abs() < 0.5, "added {added}");
    let volume = wp.volume();
    assert!((volume.total_mm3 - 5660.0).abs() < 0.5, "final {}", volume.total_mm3);
    assert!((volume.total_mm3 - (6000.0 - removed + added)).abs() < 1e-6);
    assert!((volume.by_material[&2] - 20.0).abs() < 0.5);
}
