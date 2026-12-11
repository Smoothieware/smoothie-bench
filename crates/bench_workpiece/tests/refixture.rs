//! Workpiece transfer preserves source geometry and edit history across target lattices.
mod common;

use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::types::{MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DAffine3, DQuat, DVec3};

#[test]
fn quarter_turn_of_an_edited_block_matches_target_frame_geometry() {
    let mut source = common::block("source", DVec3::new(8.0, 6.0, 4.0), 0.25);
    common::apply(
        &mut source,
        &EditOp::SubtractBox { min: DVec3::new(1.0, 2.0, 3.0), max: DVec3::new(3.0, 5.0, 5.0) },
    );
    common::apply(
        &mut source,
        &EditOp::AddBox {
            min: DVec3::new(1.25, 2.25, 3.0),
            max: DVec3::new(2.75, 4.75, 4.0),
            material: MaterialId(1),
            tag: TagId(9),
        },
    );
    let mut expected = common::block("target", DVec3::new(6.0, 8.0, 4.0), 0.25);
    common::apply(
        &mut expected,
        &EditOp::SubtractBox { min: DVec3::new(1.0, 1.0, 3.0), max: DVec3::new(4.0, 3.0, 5.0) },
    );
    common::apply(
        &mut expected,
        &EditOp::AddBox {
            min: DVec3::new(1.25, 1.25, 3.0),
            max: DVec3::new(3.75, 2.75, 4.0),
            material: MaterialId(1),
            tag: TagId(9),
        },
    );
    let transform = DAffine3::from_rotation_translation(
        DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
        DVec3::new(6.0, 0.0, 0.0),
    );
    let original = source.checksum();
    let (rebuilt, report) = source.resample_into(expected.config().clone(), transform).unwrap();
    assert_eq!(source.checksum(), original);
    assert_eq!(rebuilt.checksum(), expected.checksum());
    assert_eq!(report.new_checksum, expected.checksum());
    assert!(report.max_deviation_estimate_mm.abs() < f64::EPSILON);
    assert_eq!(rebuilt.journal().epoch(), source.journal().epoch() + 1);
}

#[test]
fn angled_transfer_can_be_rebuilt_back_and_at_another_pitch() {
    let shape = InitialShape::BlockWithOffset {
        min: DVec3::new(2.0, 2.0, 1.0),
        max: DVec3::new(6.0, 6.0, 3.0),
        material: MaterialId(1),
    };
    let config = WorkpieceConfig::new("workshop", DVec3::ZERO, DVec3::splat(8.0), 0.1, shape);
    let mut source = TriDexelWorkpiece::create(config, 1).unwrap();
    common::apply(
        &mut source,
        &EditOp::SubtractBox { min: DVec3::new(3.0, 3.0, 2.0), max: DVec3::new(5.0, 5.0, 3.5) },
    );
    let rotation = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_6);
    let center = DVec3::splat(4.0);
    let transform = DAffine3::from_rotation_translation(rotation, center - rotation * center);
    let (turned, angled) = source.resample_into(source.config().clone(), transform).unwrap();
    assert!((angled.old_volume_mm3 - angled.new_volume_mm3).abs() < 0.6, "{angled:?}");
    let mut target = source.config().clone();
    target.full_pitch_mm = 0.2;
    let (back, result) = turned.resample_into(target, transform.inverse()).unwrap();
    assert!((source.volume().total_mm3 - result.new_volume_mm3).abs() < 0.5, "{result:?}");
    assert!((back.config().full_pitch_mm - 0.2).abs() < f64::EPSILON);
    assert!(source.resample_into(source.config().clone(), DAffine3::from_scale(DVec3::splat(2.0))).is_err());
}

#[test]
fn an_import_without_history_supports_aligned_and_weighted_transfer() {
    use bench_workpiece::export::{decode_sbwp, encode_sbwp};
    let shape = InitialShape::BlockWithOffset {
        min: DVec3::new(1.1, 2.1, 2.1),
        max: DVec3::new(6.1, 5.1, 4.1),
        material: MaterialId(1),
    };
    let config = WorkpieceConfig::new("snap", DVec3::ZERO, DVec3::splat(8.0), 0.25, shape);
    let mut full = TriDexelWorkpiece::create(config, 1).unwrap();
    common::apply(
        &mut full,
        &EditOp::AddBox {
            min: DVec3::new(4.1, 3.1, 4.1),
            max: DVec3::new(5.1, 4.1, 5.1),
            material: MaterialId(1),
            tag: TagId(9),
        },
    );
    let tiles = full.tiles().map(|(_, tile)| tile.as_ref().clone()).collect();
    let mut snapshot = TriDexelWorkpiece::create(full.config().clone(), 1).unwrap();
    snapshot.install(tiles, vec![], full.config().initial.clone());
    let snapshot = decode_sbwp(&encode_sbwp(&snapshot), 1).unwrap();
    assert_eq!(snapshot.checksum(), full.checksum());

    let rotation = DAffine3::from_rotation_translation(
        DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
        DVec3::new(8.0, 0.0, 0.0),
    );
    let (permuted, report) = snapshot.resample_into(snapshot.config().clone(), rotation).unwrap();
    let (reference, _) = full.resample_into(full.config().clone(), rotation).unwrap();
    assert!(report.max_deviation_estimate_mm.abs() < f64::EPSILON);
    assert_eq!(permuted.checksum(), reference.checksum());
    assert_eq!(decode_sbwp(&encode_sbwp(&permuted), 3).unwrap().checksum(), permuted.checksum());

    let mut cfg = snapshot.config().clone();
    cfg.full_pitch_mm = 0.5;
    let (_, report) = snapshot.resample_into(cfg, DAffine3::IDENTITY).unwrap();
    assert!((report.max_deviation_estimate_mm - 0.375).abs() < f64::EPSILON);
    assert!((report.new_volume_mm3 - report.old_volume_mm3).abs() < 3.0, "{report:?}");
}
