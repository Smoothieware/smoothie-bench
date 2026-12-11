//! A client that follows the change journal (plan 12 AR-17) keeps the same tile set as the workpiece through
//! random level changes and edits: it reads `dirty_tiles_since`, fetches each listed tile (or drops it when the
//! workpiece no longer has it) and ends with exactly the workpiece's tiles and versions.
mod common;

use bench_types::SimTime;
use bench_workpiece::journal::DirtyRead;
use bench_workpiece::ops::{InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{CellId, MaterialId, TileId};
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, cut, flat};
use glam::DVec3;
use std::collections::BTreeMap;

fn snapshot(wp: &TriDexelWorkpiece) -> BTreeMap<TileId, u64> {
    wp.tiles().map(|(id, tile)| (*id, tile.version())).collect()
}

/// Catches up with the journal like a UI client; returns the new client version.
fn follow(wp: &TriDexelWorkpiece, client: &mut BTreeMap<TileId, u64>, since: u64) -> u64 {
    match wp.journal().dirty_tiles_since(since) {
        DirtyRead::Tiles(tiles) => {
            for (id, _) in tiles {
                match wp.tile(&id) {
                    Some(tile) => client.insert(id, tile.version()),
                    None => client.remove(&id),
                };
            }
        }
        DirtyRead::Reset { .. } | DirtyRead::TooOld { .. } => *client = snapshot(wp),
    }
    wp.version()
}

#[test]
fn a_journal_client_rebuilds_the_tile_set_through_random_level_changes() {
    let mut cfg = WorkpieceConfig::new(
        "client",
        DVec3::ZERO,
        DVec3::new(60.0, 60.0, 20.0),
        0.1,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = 3;
    let mut wp = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    let mut client = snapshot(&wp);
    let mut since = wp.version();
    let mut seed = 0x1234_5678_u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let tool = flat(3.0);
    for round in 0..24 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let cell = CellId { x: next(3) as i32, y: next(3) as i32, z: 0 };
        #[allow(clippy::cast_possible_truncation)]
        let level = next(5) as i8;
        wp.set_cell_level_now(cell, level, SimTime(round)).expect("level change");
        if round % 3 == 0 {
            #[allow(clippy::cast_precision_loss)]
            let y = 5.0 + next(50) as f64;
            apply(&mut wp, &cut(&tool, DVec3::new(-5.0, y, 18.0), DVec3::new(65.0, y, 18.0), 0.1));
        }
        // The client catches up only every other round, so some changes arrive batched.
        if round % 2 == 1 {
            since = follow(&wp, &mut client, since);
            assert_eq!(client, snapshot(&wp), "round {round}: the client's tiles match the workpiece");
        }
    }
    follow(&wp, &mut client, since);
    assert_eq!(client, snapshot(&wp));
    assert!(wp.cell_levels().levels_in_use().count() > 1, "the run mixed levels");
}
