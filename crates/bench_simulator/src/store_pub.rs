//! Publication of the workpiece into the shared-memory tile store (spec 01 1.6.3, plan 04 WP-34): the
//! simulator is the single writer; main and renderers map the store read-only and copy records out.
//!
//! M3 publishes on the simulation thread, at most every [`PUBLISH_EVERY`] (the spec's separate `journal`
//! thread is deferred; assumption in the M3 report). Order per cycle: tile records, directory entries, global
//! epoch (inside `StoreWriter::publish`), then the caller sends the announcement and the `JournalBatch`.
use bench_workpiece::journal::DirtyRead;
use bench_workpiece::shm::record::{encode_record, RecordGeometry};
use bench_workpiece::shm::store_writer::{StoreAnnouncement, StoreWriter, TileUpdate, DEFAULT_SEGMENT_BYTES};
use bench_workpiece::tile::TileView;
use bench_workpiece::{TileId, TriDexelWorkpiece, WorkpieceError};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Shortest time between two publications.
pub const PUBLISH_EVERY: Duration = Duration::from_millis(33);

/// The simulator's tile store and what it last published.
#[derive(Debug)]
pub struct StorePublisher {
    writer: StoreWriter,
    epoch: u32,
    version: u64,
    last: Option<Instant>,
}

impl StorePublisher {
    /// A new, empty store (`store_id` should differ per simulator generation).
    ///
    /// # Errors
    /// The memfd could not be created or sealed.
    pub fn create(store_id: u64) -> Result<Self, WorkpieceError> {
        Ok(Self {
            writer: StoreWriter::create(store_id, 0, DEFAULT_SEGMENT_BYTES)?,
            epoch: 0,
            version: 0,
            last: None,
        })
    }

    /// Descriptors a new reader needs.
    #[must_use]
    pub fn full_announcement(&self) -> StoreAnnouncement {
        self.writer.full_announcement()
    }

    /// Store id.
    #[must_use]
    pub fn store_id(&self) -> u64 {
        self.writer.store_id()
    }

    /// Publishes what changed since the last call when due (`force` skips the rate limit). `epoch` is the
    /// host's workpiece epoch: a change republishes everything and drops tiles of the old workpiece.
    /// Returns `None` when nothing was due.
    ///
    /// # Errors
    /// The store could not grow.
    pub fn publish(
        &mut self,
        wp: Option<&TriDexelWorkpiece>,
        epoch: u32,
        now: Instant,
        force: bool,
    ) -> Result<Option<StoreAnnouncement>, WorkpieceError> {
        let version = wp.map_or(0, TriDexelWorkpiece::version);
        if epoch == self.epoch && version == self.version {
            return Ok(None);
        }
        if !force && self.last.is_some_and(|t| now.duration_since(t) < PUBLISH_EVERY) {
            return Ok(None);
        }
        let dirty = wp.filter(|_| epoch == self.epoch).and_then(|wp| {
            match wp.journal().dirty_tiles_since(self.version) {
                DirtyRead::Tiles(tiles) => Some(tiles),
                DirtyRead::TooOld { .. } | DirtyRead::Reset { .. } => None,
            }
        });
        let full = dirty.is_none();
        let mut updates = Vec::new();
        let mut keep = BTreeSet::new();
        if let Some(wp) = wp {
            let ids: Vec<TileId> = dirty.map_or_else(
                || wp.display_tile_ids().collect(),
                |tiles| tiles.into_iter().map(|(id, _)| id).collect(),
            );
            for id in ids {
                if full {
                    keep.insert(id);
                }
                updates.push(match wp.display_tile(&id) {
                    Some(tile) => {
                        let mut record = Vec::new();
                        encode_record(
                            tile.as_ref() as &dyn TileView,
                            &RecordGeometry::of(wp.dims(), id),
                            epoch,
                            &mut record,
                        );
                        TileUpdate { id, version: tile.version, record: Some(record) }
                    }
                    None => TileUpdate { id, version, record: None },
                });
            }
        }
        if full {
            self.writer.set_workpiece_epoch(epoch);
            for id in self.writer.placed_ids() {
                if !keep.contains(&id) {
                    updates.push(TileUpdate { id, version, record: None });
                }
            }
        }
        let announcement = self.writer.publish(&updates, version)?;
        self.epoch = epoch;
        self.version = version;
        self.last = Some(now);
        Ok(Some(announcement))
    }
}
