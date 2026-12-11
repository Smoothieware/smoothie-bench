//! Shared-memory tile store tests (plan 04 WP-34): publish, replace, remove, directory growth, reclamation.
mod common;

use bench_workpiece::shm::record::{decode_record, encode_record, RecordGeometry};
use bench_workpiece::shm::store_reader::StoreReader;
use bench_workpiece::shm::store_writer::{StoreWriter, TileUpdate};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{Axis, TileId};
use bench_workpiece::WorkpieceError;
use common::{apply, block, cut, flat};
use glam::DVec3;

fn updates(wp: &bench_workpiece::TriDexelWorkpiece) -> Vec<TileUpdate> {
    wp.tiles()
        .map(|(id, tile)| {
            let mut out = Vec::new();
            encode_record(tile.as_ref() as &dyn TileView, &RecordGeometry::of(wp.dims(), *id), 1, &mut out);
            TileUpdate { id: *id, version: tile.version, record: Some(out) }
        })
        .collect()
}

fn open(writer: &StoreWriter) -> StoreReader {
    let ann = writer.full_announcement();
    let mut reader =
        StoreReader::open(ann.directory.expect("dir"), ann.slots.expect("slots")).expect("reader");
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).expect("segment");
    }
    reader
}

#[test]
fn published_tiles_read_back_byte_identical() {
    let mut wp = block("store", DVec3::new(20.0, 20.0, 10.0), 0.25);
    let mut writer = StoreWriter::create(42, 1, 1 << 20).expect("writer");
    let first = updates(&wp);
    writer.publish(&first, wp.version()).expect("publish");
    let mut reader = open(&writer);
    assert_eq!(reader.store_id(), 42);
    assert_eq!(reader.live() as usize, first.len());
    let mut listed: Vec<TileId> =
        reader.with_epoch(StoreReader::entries).unwrap().into_iter().map(|(id, _)| id).collect();
    listed.sort();
    assert_eq!(listed, writer.placed_ids(), "entries() decodes every published key");
    writer.set_workpiece_epoch(7);
    assert_eq!(reader.workpiece_epoch(), 1, "epoch changes with its tile publication");
    reader.with_epoch(|r| {
        for update in &first {
            let (info, bytes) = r.read_record(&update.id).expect("read").expect("present");
            assert_eq!(info.version, update.version);
            assert_eq!(Some(&bytes), update.record.as_ref());
            decode_record(&bytes).expect("valid record");
        }
    });
    apply(&mut wp, &cut(&flat(6.0), DVec3::new(10.0, 10.0, 12.0), DVec3::new(10.0, 10.0, 5.0), 0.25));
    let second = updates(&wp);
    let ann = writer.publish(&second, wp.version()).expect("republish");
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).expect("segment");
    }
    reader.with_epoch(|r| {
        for update in &second {
            let (_, bytes) = r.read_record(&update.id).expect("read").expect("present");
            assert_eq!(Some(&bytes), update.record.as_ref());
        }
    });
    assert_eq!(reader.latest_version(), wp.version());
    assert_eq!(reader.workpiece_epoch(), 7);
}

#[test]
fn removed_tiles_disappear_and_space_is_reclaimed_once_readers_move_on() {
    let wp = block("rm", DVec3::new(10.0, 10.0, 10.0), 0.5);
    let mut writer = StoreWriter::create(7, 1, 1 << 20).expect("writer");
    let all = updates(&wp);
    writer.publish(&all, 1).expect("publish");
    let reader = open(&writer);
    let gone = all[0].id;
    writer.publish(&[TileUpdate { id: gone, version: 2, record: None }], 2).expect("remove");
    assert!(reader.lookup(&gone).unwrap().is_none());
    assert_eq!(writer.tile_count(), all.len() - 1);
    assert_eq!(writer.retired_count(), 1);
    // No reader is inside an epoch: the next publication frees the retired record.
    writer.publish(&[], 3).expect("empty publish");
    assert_eq!(writer.retired_count(), 0);
}

#[test]
fn writer_and_reader_do_not_turn_concurrent_replacements_into_misses() {
    let id = TileId { axis: Axis::Z, level: 0, u: 0, v: 0, w: 0 };
    let mut writer = StoreWriter::create(13, 1, 1 << 20).unwrap();
    let publish = |writer: &mut StoreWriter, version: u64| {
        writer
            .publish(&[TileUpdate { id, version, record: Some(version.to_le_bytes().to_vec()) }], version)
            .unwrap();
    };
    publish(&mut writer, 1);
    let reader = open(&writer);
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for version in 2..=400 {
                publish(&mut writer, version);
            }
        });
        start.wait();
        for _ in 0..400 {
            match reader.with_epoch(|reader| reader.read_record(&id)) {
                Ok(Some((entry, payload))) => assert_eq!(payload, entry.version.to_le_bytes()),
                Err(WorkpieceError::TileBusy(_)) => {}
                other => panic!("a published tile disappeared or was corrupted: {other:?}"),
            }
        }
    });
    let (entry, payload) = reader.with_epoch(|reader| reader.read_record(&id)).unwrap().unwrap();
    assert_eq!((entry.version, payload), (400, 400u64.to_le_bytes().to_vec()));
}

#[test]
fn the_directory_grows_and_readers_follow_the_announcement() {
    let mut writer = StoreWriter::create(9, 1, 1 << 20).expect("writer");
    let record = |n: i32| {
        let id = TileId { axis: Axis::Z, level: 0, u: n, v: 0, w: 0 };
        TileUpdate { id, version: 1, record: Some(n.to_le_bytes().to_vec()) }
    };
    let many: Vec<_> = (0..4000).map(record).collect();
    writer.publish(&many[..10], 1).expect("publish");
    let mut reader = open(&writer);
    let before = reader.publication().expect("completed publication");
    let ann = writer.publish(&many[10..], 2).expect("grow");
    assert!(reader.superseded());
    assert!(reader.publication().is_none(), "old directory cannot prove a miss after growth");
    reader.replace_directory(ann.directory.expect("new directory")).expect("switch");
    let after = reader.publication().expect("completed publication after growth");
    assert_ne!(before, after);
    assert_eq!(after.version, 2);
    for (index, fd) in ann.segments {
        reader.add_segment(index, fd).expect("segment");
    }
    reader.with_epoch(|r| {
        for update in &many {
            let (_, bytes) = r.read_record(&update.id).expect("read").expect("present");
            assert_eq!(Some(&bytes), update.record.as_ref());
        }
    });
}
