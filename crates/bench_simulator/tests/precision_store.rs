//! The shared store publishes one version of sparse precision coverage at a time.
use bench_simulator::store_pub::StorePublisher;
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::resolution::precision::PrecisionRequest;
use bench_workpiece::shm::record::decode_record;
use bench_workpiece::shm::store_reader::StoreReader;
use bench_workpiece::types::{Aabb, Axis, MaterialId};
use bench_workpiece::{TileId, TriDexelWorkpiece};
use glam::DVec3;
use std::time::Instant;

#[test]
fn sparse_empty_leaves_replace_and_restore_base_keys_in_the_shared_directory() {
    let mut stock = TriDexelWorkpiece::create(
        WorkpieceConfig::new(
            "precision",
            DVec3::ZERO,
            DVec3::splat(22.0),
            0.1,
            InitialShape::Block { material: MaterialId(1) },
        ),
        1,
    )
    .unwrap();
    stock
        .apply(
            &EditOp::SubtractBox { min: DVec3::new(9.5, 9.5, 0.0), max: DVec3::new(11.5, 11.5, 22.0) },
            SimTime(1),
            &ChangeSource::User,
        )
        .unwrap();
    let hash = stock.checksum();
    let base = TileId { axis: Axis::Z, level: 0, u: 3, v: 3, w: 0 };
    assert!(stock.tile(&base).is_some());
    let anchor = DVec3::new(10.3, 10.3, 18.0);
    let request =
        PrecisionRequest { anchor, bounds: Aabb { min: anchor, max: anchor }, level: -4, ray_limit: 200_000 };
    let mut writer = StorePublisher::create(77).unwrap();
    writer.publish(Some(&stock), 1, Instant::now(), true).unwrap();
    let ann = writer.full_announcement();
    let mut reader = StoreReader::open(ann.directory.unwrap(), ann.slots.unwrap()).unwrap();
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).unwrap();
    }
    let original = reader.with_epoch(|store| store.read_record(&base)).unwrap().unwrap().1;
    let result = stock.prepare_precision_window(request).unwrap().unwrap().run(100_000_000).unwrap();
    let fine = TileId { axis: Axis::Z, level: -4, u: 51, v: 51, w: 0 };
    assert!(result.plan().contains(&fine));
    assert!(result.plan().replaces(&base));
    assert!(!result.tiles().contains_key(&fine));
    let version = stock.finish_precision_window(result, SimTime(2)).unwrap();
    assert_eq!(stock.checksum(), hash);
    assert!(stock.tile(&base).is_some());
    let ann = writer.publish(Some(&stock), 1, Instant::now(), true).unwrap().unwrap();
    if let Some(fd) = ann.directory {
        reader.replace_directory(fd).unwrap();
    }
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).unwrap();
    }
    assert_eq!(reader.latest_version(), version);
    assert!(reader.with_epoch(|store| store.read_record(&base)).unwrap().is_none());
    let (meta, data) = reader.with_epoch(|store| store.read_record(&fine)).unwrap().unwrap();
    assert_eq!(meta.version, version);
    let decoded = decode_record(&data).unwrap();
    assert_eq!(decoded.header.id.level, -4);
    assert!(reader.with_epoch(|store| store.read_record(&TileId { u: 300, ..fine })).unwrap().is_none());

    assert!(stock.retire_precision_window(SimTime(3)));
    assert!(!stock.retire_precision_window(SimTime(3)));
    let ann = writer.publish(Some(&stock), 1, Instant::now(), true).unwrap().unwrap();
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).unwrap();
    }
    assert!(reader.with_epoch(|store| store.read_record(&fine)).unwrap().is_none());
    assert_eq!(reader.with_epoch(|store| store.read_record(&base)).unwrap().unwrap().1, original);
}
