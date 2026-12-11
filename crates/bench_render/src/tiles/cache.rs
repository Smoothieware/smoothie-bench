//! Renderer-private tile copies keyed by publication identity and tile version.
use bench_workpiece::shm::record::{decode_record, TileRecord};
use bench_workpiece::shm::store_reader::StoreReader;
use bench_workpiece::types::TileId;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const MAX_RECORD_BYTES: usize = 256 * 1024 * 1024;

/// A renderer's bounded cache of decoded workpiece records. It never keeps shared-memory references.
#[derive(Default)]
pub struct TileCache {
    source: Option<(u64, u32)>,
    tiles: HashMap<TileId, CachedTile>,
    oldest: BTreeSet<(u64, TileId)>,
    tick: u64,
    bytes: usize,
}

struct CachedTile {
    record: Arc<TileRecord>,
    used: u64,
    bytes: usize,
}

enum TileCopy {
    Reused(Arc<TileRecord>),
    Copied { id: TileId, version: u64, bytes: Vec<u8> },
}

pub(super) struct CopiedTiles {
    pub records: Vec<Arc<TileRecord>>,
    pub stable: bool,
    pub hits: u64,
    pub copied_bytes: usize,
}

impl TileCache {
    pub(super) fn acquire(
        &mut self,
        store: &StoreReader,
        epoch: u32,
        visible: impl Fn(&TileId) -> bool,
    ) -> Result<CopiedTiles, String> {
        let before = store.publication();
        if store.workpiece_epoch() != epoch {
            return Err("workpiece changed since the selected snapshot".into());
        }
        let source = (store.store_id(), epoch);
        if self.source != Some(source) {
            self.tiles.clear();
            self.oldest.clear();
            self.bytes = 0;
            self.source = Some(source);
        }
        let copies = store.with_epoch(|store| -> Result<Vec<_>, String> {
            let entries = store.entries().map_err(|error| error.to_string())?;
            let mut size = 0usize;
            let mut copies = Vec::new();
            for (id, info) in entries {
                if !visible(&id) {
                    continue;
                }
                size = size.saturating_add(info.len as usize);
                if size > MAX_RECORD_BYTES {
                    return Err("workpiece publication exceeds the renderer tile memory limit".into());
                }
                if let Some(record) = self.hit(id, info.version) {
                    copies.push(TileCopy::Reused(record));
                } else if let Some((info, bytes)) =
                    store.read_record(&id).map_err(|error| error.to_string())?
                {
                    copies.push(TileCopy::Copied { id, version: info.version, bytes });
                }
            }
            Ok(copies)
        })?;
        let after = store.publication();
        if store.workpiece_epoch() != epoch {
            return Err("workpiece changed during the render tile copy".into());
        }

        let mut hits = 0u64;
        let mut copied_bytes = 0usize;
        let mut records = Vec::with_capacity(copies.len());
        // Decode and allocate private data after releasing the reader epoch.
        for copy in copies {
            match copy {
                TileCopy::Reused(tile) => {
                    hits += 1;
                    records.push(tile);
                }
                TileCopy::Copied { id, version, bytes } => {
                    let tile = decode_record(&bytes).map_err(|error| error.to_string())?;
                    if tile.header.id != id || tile.header.version != version || tile.header.epoch != epoch {
                        return Err(
                            "workpiece tile record key, epoch or version disagrees with its directory".into(),
                        );
                    }
                    copied_bytes = copied_bytes.saturating_add(bytes.len());
                    let record = Arc::new(tile);
                    let estimated_bytes = bytes.len().saturating_mul(2).saturating_add(256);
                    self.insert(id, Arc::clone(&record), estimated_bytes);
                    records.push(record);
                }
            }
        }
        Ok(CopiedTiles { records, hits, copied_bytes, stable: before.is_some() && before == after })
    }

    fn hit(&mut self, id: TileId, version: u64) -> Option<Arc<TileRecord>> {
        let tile = self.tiles.get_mut(&id).filter(|tile| tile.record.header.version == version)?;
        self.oldest.remove(&(tile.used, id));
        self.tick += 1;
        tile.used = self.tick;
        self.oldest.insert((tile.used, id));
        Some(Arc::clone(&tile.record))
    }

    fn insert(&mut self, id: TileId, record: Arc<TileRecord>, bytes: usize) {
        if let Some(prior) = self.tiles.remove(&id) {
            self.oldest.remove(&(prior.used, id));
            self.bytes -= prior.bytes;
        }
        if bytes > MAX_RECORD_BYTES {
            return;
        }
        while self.bytes + bytes > MAX_RECORD_BYTES {
            let Some((_, oldest)) = self.oldest.pop_first() else {
                break;
            };
            if let Some(evicted) = self.tiles.remove(&oldest) {
                self.bytes -= evicted.bytes;
            }
        }
        self.tick += 1;
        self.oldest.insert((self.tick, id));
        self.tiles.insert(id, CachedTile { record, used: self.tick, bytes });
        self.bytes += bytes;
    }
}
