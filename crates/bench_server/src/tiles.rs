//! Main's side of a session's workpiece (spec 01 1.6.3, spec 06 6.14 and 6.15, plan 04 WP-34 and WP-36): the
//! read-only view of the simulator's shared-memory tile store and the change journal ring the API serves.
//!
//! The bridge thread feeds it the simulator's `TileStore` announcements (with their received descriptors) and
//! `JournalBatch` messages; HTTP handlers and WebSocket subscriptions read it. The simulator publishes tiles
//! before it sends the batch that names them, so a client that sees an entry can fetch the tile.
use bench_types::workpiece::{TileList, TileListItem, WorkpieceChangeEntry, WorkpieceJournal};
use bench_wire::ipc::{JournalBatch, TileStoreAnnounce};
use bench_workpiece::shm::store_reader::{EntryInfo, StoreDescriptors, StorePublication, StoreReader};
use bench_workpiece::{Axis, TileId, WorkpieceError};
use std::collections::{BTreeMap, VecDeque};
use std::os::fd::RawFd;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::broadcast;

/// Entries the journal ring keeps (spec 06 6.15: older `since` values answer `is_complete: false`).
pub const JOURNAL_CAPACITY: usize = 100_000;

/// Most entries one journal response carries.
pub const MAX_JOURNAL_LIMIT: usize = 10_000;

/// One batch of changes as pushed to WebSocket subscribers.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeBatch {
    /// Workpiece id.
    pub workpiece_id: String,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Entries, oldest first.
    pub changes: Vec<WorkpieceChangeEntry>,
}

#[derive(Debug, Default)]
struct Ring {
    workpiece_id: String,
    epoch: u32,
    entries: VecDeque<WorkpieceChangeEntry>,
    /// Newest version dropped from the front (a `since` below it cannot be answered completely).
    dropped_through: Option<u64>,
}

pub(crate) type TileSnapshot = (u64, u32, Vec<(TileId, u64, Vec<u8>)>);

pub(crate) enum TileLookup {
    NoStore,
    Published(EntryInfo, Vec<u8>, u32),
    Absent(StorePublication),
    PublicationChanged,
}

/// Tile store reader and change journal of one session.
#[derive(Debug)]
pub struct TileAccess {
    store: Mutex<MappedStore>,
    ring: Mutex<Ring>,
    changes: broadcast::Sender<Arc<ChangeBatch>>,
}

#[derive(Debug, Default)]
struct MappedStore {
    reader: Option<StoreReader>,
    render_export: Option<Arc<StoreDescriptors>>,
}

impl Default for TileAccess {
    fn default() -> Self {
        Self {
            store: Mutex::default(),
            ring: Mutex::new(Ring::default()),
            changes: broadcast::channel(256).0,
        }
    }
}

/// Closes descriptors received over the control channel once the reader holds its own duplicates.
fn close_received(fds: &[RawFd]) {
    for &fd in fds {
        // SAFETY: each descriptor arrived with this message, is owned here and is closed exactly once.
        #[allow(unsafe_code)]
        unsafe {
            libc::close(fd);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl TileAccess {
    /// Retain the current tile mappings for a queued capture, including across a simulator restart.
    pub(crate) fn render_descriptors(&self) -> Result<Option<Arc<StoreDescriptors>>, WorkpieceError> {
        let mut store = lock(&self.store);
        let Some(reader) = store.reader.as_ref() else { return Ok(None) };
        if store.render_export.as_ref().is_none_or(|export| export.epoch != reader.workpiece_epoch()) {
            store.render_export = Some(Arc::new(reader.descriptors()?));
        }
        Ok(store.render_export.clone())
    }

    /// Applies a `TileStore` announcement; `fds` are the descriptors that came with it (always closed here).
    ///
    /// # Errors
    /// The descriptors do not form a valid store (the reader is then dropped until the next full announcement).
    pub fn announce(&self, message: &TileStoreAnnounce, fds: &[RawFd]) -> Result<(), String> {
        let result = self.apply_announcement(message, fds);
        close_received(fds);
        if result.is_err() {
            *lock(&self.store) = MappedStore::default();
        }
        result
    }

    fn apply_announcement(&self, message: &TileStoreAnnounce, fds: &[RawFd]) -> Result<(), String> {
        let expected = usize::from(message.directory) + usize::from(message.slots) + message.segments.len();
        if fds.len() != expected {
            return Err(format!("TileStore carried {} descriptors, expected {expected}", fds.len()));
        }
        let mut store = lock(&self.store);
        store.render_export = None;
        let reader = &mut store.reader;
        let mut next = fds.iter().copied();
        if message.directory && message.slots {
            let (Some(directory), Some(slots)) = (next.next(), next.next()) else { unreachable!("counted") };
            *reader = Some(StoreReader::open(directory, slots).map_err(|e| e.to_string())?);
        } else if message.directory {
            let current =
                reader.as_mut().filter(|r| r.store_id() == message.store_id).ok_or("unknown store")?;
            let directory = next.next().ok_or("missing directory")?;
            current.replace_directory(directory).map_err(|e| e.to_string())?;
        }
        let current = reader.as_mut().filter(|r| r.store_id() == message.store_id).ok_or("unknown store")?;
        for (&index, fd) in message.segments.iter().zip(next) {
            current.add_segment(index, fd).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Appends a simulator batch to the ring and pushes it to subscribers (a new workpiece or epoch starts a
    /// new ring).
    pub fn journal_batch(&self, batch: JournalBatch) {
        {
            let mut ring = lock(&self.ring);
            if ring.workpiece_id != batch.workpiece_id || ring.epoch != batch.epoch {
                *ring =
                    Ring { workpiece_id: batch.workpiece_id.clone(), epoch: batch.epoch, ..Ring::default() };
            }
            for entry in &batch.changes {
                if ring.entries.len() >= JOURNAL_CAPACITY {
                    let dropped = ring.entries.pop_front().map(|e| e.version);
                    ring.dropped_through = dropped.max(ring.dropped_through);
                }
                ring.entries.push_back(entry.clone());
            }
        }
        let batch =
            ChangeBatch { workpiece_id: batch.workpiece_id, epoch: batch.epoch, changes: batch.changes };
        // No subscriber is not an error.
        let _ = self.changes.send(Arc::new(batch));
    }

    /// The simulator restarted: its store is gone until the new one is announced, and clients must refetch.
    pub fn simulator_restarted(&self) {
        *lock(&self.store) = MappedStore::default();
        let (workpiece_id, epoch, version) = {
            let ring = lock(&self.ring);
            (ring.workpiece_id.clone(), ring.epoch, ring.entries.back().map_or(0, |e| e.version))
        };
        if !workpiece_id.is_empty() {
            let reset = WorkpieceChangeEntry {
                version,
                kind: "reset".into(),
                tiles: Vec::new(),
                source: "simulator_restart".into(),
                sim_time_us: 0,
            };
            self.journal_batch(JournalBatch { workpiece_id, epoch, changes: vec![reset] });
        }
    }

    /// New change batches.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<ChangeBatch>> {
        self.changes.subscribe()
    }

    /// The published tiles of set `axis` (every set when `None`), sorted by id; `None` without a store.
    ///
    /// # Errors
    /// The directory could not be read without missing unstable entries.
    pub fn list(&self, axis: Option<Axis>) -> Result<Option<TileList>, WorkpieceError> {
        let store = lock(&self.store);
        let Some(reader) = store.reader.as_ref() else { return Ok(None) };
        let (epoch, version, entries) =
            reader.with_epoch(|r| (r.workpiece_epoch(), r.latest_version(), r.entries()));
        let mut entries = entries?;
        entries.retain(|(id, _)| axis.is_none_or(|a| id.axis == a));
        entries.sort_by_key(|(id, _)| *id);
        let items = entries
            .into_iter()
            .map(|(id, info)| TileListItem { tile: id.to_string(), version: info.version, bytes: info.len })
            .collect();
        Ok(Some(TileList { epoch, version, items }))
    }

    pub(crate) fn level_counts(&self, epoch: u32) -> Option<BTreeMap<i8, u64>> {
        let store = lock(&self.store);
        store.reader.as_ref()?.with_epoch(|r| {
            let before = r.publication().filter(|stamp| stamp.epoch == epoch)?;
            let mut counts = BTreeMap::new();
            for (id, _) in r.entries().ok()? {
                *counts.entry(id.level).or_default() += 1;
            }
            (r.publication() == Some(before)).then_some(counts)
        })
    }

    /// Looks up a tile. A confirmed miss requires one completed publication spanning the entire lookup.
    pub(crate) fn record(&self, id: &TileId) -> Result<TileLookup, WorkpieceError> {
        let store = lock(&self.store);
        let Some(reader) = store.reader.as_ref() else { return Ok(TileLookup::NoStore) };
        reader.with_epoch(|r| {
            let before = r.publication();
            if let Some((info, bytes)) = r.read_record(id)? {
                return Ok(TileLookup::Published(info, bytes, r.workpiece_epoch()));
            }
            match before {
                Some(stamp) if Some(stamp) == r.publication() => Ok(TileLookup::Absent(stamp)),
                _ => Ok(TileLookup::PublicationChanged),
            }
        })
    }

    /// Check the relevant directory slots before committing a multipart response.
    pub(crate) fn preflight(
        &self,
        ids: Option<impl Iterator<Item = TileId>>,
    ) -> Result<bool, WorkpieceError> {
        let store = lock(&self.store);
        let Some(reader) = store.reader.as_ref() else { return Ok(false) };
        reader.with_epoch(|reader| {
            if let Some(ids) = ids {
                for id in ids {
                    let _ = reader.lookup(&id)?;
                }
            } else {
                // A mesh can read tiles outside the requested footprint for its halo.
                let _ = reader.entries()?;
            }
            Ok(true)
        })
    }

    pub(crate) fn snapshot_records(
        &self,
        selects: impl Fn(TileId) -> bool,
        max_bytes: u64,
    ) -> Result<Option<TileSnapshot>, WorkpieceError> {
        let store = lock(&self.store);
        let Some(reader) = store.reader.as_ref() else { return Ok(None) };
        reader.with_epoch(|reader| {
            let epoch = reader.workpiece_epoch();
            let version = reader.latest_version();
            let mut entries = reader.entries()?;
            entries.retain(|(id, _)| selects(*id));
            entries.sort_unstable_by_key(|(id, _)| *id);
            if entries.iter().map(|(_, info)| u64::from(info.len)).sum::<u64>() > max_bytes {
                return Err(WorkpieceError::Store(
                    "mesh region exceeds the tile snapshot memory limit".into(),
                ));
            }
            let mut records = Vec::with_capacity(entries.len());
            let changed =
                || WorkpieceError::Store("tile store changed while collecting a mesh snapshot".into());
            for (id, expected) in entries {
                let (actual, bytes) = reader.read_record(&id)?.ok_or_else(changed)?;
                if expected != actual {
                    return Err(changed());
                }
                records.push((id, actual.version, bytes));
            }
            if reader.workpiece_epoch() != epoch || reader.latest_version() != version {
                return Err(changed());
            }
            Ok(Some((reader.store_id(), epoch, records)))
        })
    }

    /// Journal entries after `since` (at most `limit`).
    #[must_use]
    pub fn journal(&self, workpiece_id: &str, since: u64, limit: usize) -> WorkpieceJournal {
        let ring = lock(&self.ring);
        let version = ring.entries.back().map_or(since, |e| e.version);
        let mut journal = WorkpieceJournal {
            workpiece_id: workpiece_id.into(),
            epoch: ring.epoch,
            since,
            version,
            is_complete: true,
            reason: None,
            changes: Vec::new(),
        };
        if ring.workpiece_id != workpiece_id {
            journal.version = since;
            return journal;
        }
        if ring.dropped_through.is_some_and(|d| since < d) {
            journal.is_complete = false;
            journal.reason = Some("too_old".into());
        }
        let limit = limit.clamp(1, MAX_JOURNAL_LIMIT);
        // Versions only grow within one ring, so binary search skips the older entries instead of scanning them.
        let first = ring.entries.partition_point(|e| e.version <= since);
        journal.changes = ring.entries.iter().skip(first).take(limit).cloned().collect();
        if journal.changes.len() == limit {
            journal.version = journal.changes.last().map_or(version, |e| e.version);
            journal.is_complete = false;
            journal.reason.get_or_insert_with(|| "limit".into());
        }
        journal
    }

    /// Store and journal counters for `GET .../stats`.
    #[must_use]
    pub fn stats(&self) -> serde_json::Value {
        let store = lock(&self.store).reader.as_ref().map(|r| {
            r.with_epoch(|r| {
                serde_json::json!({
                    "store_id": r.store_id(),
                    "workpiece_epoch": r.workpiece_epoch(),
                    "latest_version": r.latest_version(),
                    "live_tiles": r.live(),
                })
            })
        });
        let ring = lock(&self.ring);
        serde_json::json!({
            "store": store,
            "journal": {
                "entries": ring.entries.len(),
                "capacity": JOURNAL_CAPACITY,
                "oldest_version": ring.entries.front().map(|e| e.version),
                "newest_version": ring.entries.back().map(|e| e.version),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_workpiece::shm::store_writer::StoreWriter;
    use std::os::fd::{AsRawFd, IntoRawFd};

    fn announce(access: &TileAccess, writer: &StoreWriter) {
        let announcement = writer.full_announcement();
        let reader = StoreReader::open(announcement.directory.unwrap(), announcement.slots.unwrap()).unwrap();
        let export = reader.descriptors().unwrap();
        let fds = [export.directory.into_raw_fd(), export.slots.into_raw_fd()];
        access
            .announce(
                &TileStoreAnnounce {
                    store_id: export.id,
                    workpiece_epoch: export.epoch,
                    directory: true,
                    slots: true,
                    segments: vec![],
                },
                &fds,
            )
            .unwrap();
    }

    #[test]
    fn camera_store_export_reuses_mappings_and_survives_simulator_restart() {
        let access = TileAccess::default();
        let mut writer = StoreWriter::create(0xfa, 1, 64 * 1024).unwrap();
        assert!(access.render_descriptors().unwrap().is_none());
        announce(&access, &writer);
        let admitted = access.render_descriptors().unwrap().unwrap();
        let next = access.render_descriptors().unwrap().unwrap();
        assert!(Arc::ptr_eq(&admitted, &next));
        writer.set_workpiece_epoch(2);
        writer.publish(&[], 3).unwrap();
        let new_epoch = access.render_descriptors().unwrap().unwrap();
        assert!(!Arc::ptr_eq(&admitted, &new_epoch));
        assert_eq!((admitted.epoch, new_epoch.epoch), (1, 2));
        access.simulator_restarted();
        assert!(access.render_descriptors().unwrap().is_none());
        drop(writer);
        let replacement = StoreWriter::create(0xfb, 1, 64 * 1024).unwrap();
        announce(&access, &replacement);
        assert_eq!(access.render_descriptors().unwrap().unwrap().id, 0xfb);
        let old = StoreReader::open(admitted.directory.as_raw_fd(), admitted.slots.as_raw_fd()).unwrap();
        assert_eq!(old.store_id(), 0xfa);
    }
}
