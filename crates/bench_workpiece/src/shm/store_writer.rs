//! Tile store writer (spec 04 4.23.2, spec 01 1.6.3, plan 04 WP-34): runs on the simulator's `journal`
//! thread. Every publication writes records into fresh space, then updates directory entries under their
//! seqlocks, then advances `global_epoch`; replaced records are retired and reused only once every live reader
//! has moved past the epoch at which they were replaced.
use super::layout::{
    dir, entry, home_slot, key_bytes, size_class, slots, DIR_MAGIC, LAYOUT_VERSION, RECORD_ALIGN,
    SEGMENT_HEADER, SEGMENT_MAGIC, SLOTS_MAGIC,
};
use super::map::{create_memfd, process_alive, seal_size, Mapping};
use crate::error::WorkpieceError;
use crate::types::TileId;
use std::collections::BTreeMap;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::atomic::Ordering;

/// Default segment size.
pub const DEFAULT_SEGMENT_BYTES: usize = 64 << 20;
const INITIAL_CAPACITY: u32 = 4096;

/// One tile update of a publication: new record bytes, or `None` to remove the tile.
#[derive(Clone, Debug)]
pub struct TileUpdate {
    /// Tile.
    pub id: TileId,
    /// Tile version.
    pub version: u64,
    /// `SBTL` record, or `None` when the tile no longer holds material.
    pub record: Option<Vec<u8>>,
}

/// Descriptors readers need (sent with `TileStore` / `TileSegments` messages).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAnnouncement {
    /// Store id.
    pub store_id: u64,
    /// New directory descriptor (initially and after growth).
    pub directory: Option<RawFd>,
    /// Reader-slot descriptor (initial announcement only).
    pub slots: Option<RawFd>,
    /// New segments: `(index, fd)`.
    pub segments: Vec<(u16, RawFd)>,
}

impl StoreAnnouncement {
    /// Whether nothing needs sending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.directory.is_none() && self.slots.is_none() && self.segments.is_empty()
    }
}

struct Placed {
    segment: u16,
    offset: u64,
    class: usize,
    slot: u32,
}

struct Segment {
    fd: OwnedFd,
    map: Mapping,
}

/// The single writer of a tile store.
pub struct StoreWriter {
    store_id: u64,
    workpiece_epoch: u32,
    dir_fd: OwnedFd,
    dir: Mapping,
    capacity: u32,
    used: u32,
    slots_fd: OwnedFd,
    slots: Mapping,
    segments: Vec<Segment>,
    segment_bytes: usize,
    bump: usize,
    free: BTreeMap<usize, Vec<(u16, u64)>>,
    retired: Vec<(u64, usize, u16, u64)>,
    placed: BTreeMap<TileId, Placed>,
}

impl std::fmt::Debug for StoreWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriter")
            .field("store_id", &self.store_id)
            .field("tiles", &self.placed.len())
            .finish_non_exhaustive()
    }
}

fn new_directory(
    store_id: u64,
    epoch: u32,
    capacity: u32,
    segment_bytes: usize,
) -> Result<(OwnedFd, Mapping), WorkpieceError> {
    let len = dir::ENTRIES + capacity as usize * dir::ENTRY;
    let fd = create_memfd("smoothie-bench-tiles-dir", len)?;
    seal_size(&fd)?;
    let map = Mapping::new(fd.as_raw_fd(), true)?;
    map.write(0, &DIR_MAGIC);
    map.write(4, &LAYOUT_VERSION.to_le_bytes());
    map.write(8, &store_id.to_le_bytes());
    map.atomic_u32(dir::WORKPIECE_EPOCH).store(epoch, Ordering::Release);
    map.atomic_u32(dir::CAPACITY).store(capacity, Ordering::Release);
    map.atomic_u64(dir::SEGMENT_BYTES).store(segment_bytes as u64, Ordering::Release);
    Ok((fd, map))
}

impl StoreWriter {
    /// Creates the directory and reader-slot memfds of a new store (no segment yet).
    pub fn create(store_id: u64, workpiece_epoch: u32, segment_bytes: usize) -> Result<Self, WorkpieceError> {
        let (dir_fd, dir) = new_directory(store_id, workpiece_epoch, INITIAL_CAPACITY, segment_bytes)?;
        let slots_fd = create_memfd("smoothie-bench-tiles-readers", slots::MEMFD_LEN)?;
        seal_size(&slots_fd)?;
        let slot_map = Mapping::new(slots_fd.as_raw_fd(), true)?;
        slot_map.write(0, &SLOTS_MAGIC);
        slot_map.write(4, &LAYOUT_VERSION.to_le_bytes());
        slot_map.write(6, &(slots::COUNT as u16).to_le_bytes());
        slot_map.write(8, &store_id.to_le_bytes());
        for i in 0..slots::COUNT {
            slot_map
                .atomic_u64(slots::FIRST + i * slots::SIZE + slots::ACTIVE)
                .store(u64::MAX, Ordering::Release);
        }
        Ok(Self {
            store_id,
            workpiece_epoch,
            dir_fd,
            dir,
            capacity: INITIAL_CAPACITY,
            used: 0,
            slots_fd,
            slots: slot_map,
            segments: Vec::new(),
            segment_bytes,
            bump: 0,
            free: BTreeMap::new(),
            retired: Vec::new(),
            placed: BTreeMap::new(),
        })
    }

    /// Store id.
    #[must_use]
    pub fn store_id(&self) -> u64 {
        self.store_id
    }

    /// Everything a new reader needs.
    #[must_use]
    pub fn full_announcement(&self) -> StoreAnnouncement {
        StoreAnnouncement {
            store_id: self.store_id,
            directory: Some(self.dir_fd.as_raw_fd()),
            slots: Some(self.slots_fd.as_raw_fd()),
            segments: self.segments.iter().enumerate().map(|(i, s)| (i as u16, s.fd.as_raw_fd())).collect(),
        }
    }

    /// Tiles currently published.
    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.placed.len()
    }

    /// Retired records not yet reusable.
    #[must_use]
    pub fn retired_count(&self) -> usize {
        self.retired.len()
    }

    /// Ids of the tiles currently published.
    #[must_use]
    pub fn placed_ids(&self) -> Vec<TileId> {
        self.placed.keys().copied().collect()
    }

    /// Sets the workpiece epoch readers see (a new workpiece or a reset); takes effect with the next publish.
    pub fn set_workpiece_epoch(&mut self, epoch: u32) {
        self.workpiece_epoch = epoch;
    }

    fn global_epoch(&self) -> u64 {
        self.dir.atomic_u64(dir::GLOBAL_EPOCH).load(Ordering::Acquire)
    }

    /// Frees retired records no live reader can still be reading; clears slots of dead readers.
    fn reclaim(&mut self) {
        let mut oldest_active = u64::MAX;
        for i in 0..slots::COUNT {
            let base = slots::FIRST + i * slots::SIZE;
            let pid = self.slots.atomic_u32(base + slots::PID).load(Ordering::Acquire);
            if pid == 0 {
                continue;
            }
            if !process_alive(pid) {
                self.slots.atomic_u64(base + slots::ACTIVE).store(u64::MAX, Ordering::Release);
                self.slots.atomic_u32(base + slots::PID).store(0, Ordering::Release);
                continue;
            }
            oldest_active =
                oldest_active.min(self.slots.atomic_u64(base + slots::ACTIVE).load(Ordering::Acquire));
        }
        let free = &mut self.free;
        self.retired.retain(|&(epoch, class, segment, offset)| {
            if epoch < oldest_active {
                free.entry(class).or_default().push((segment, offset));
                false
            } else {
                true
            }
        });
    }

    fn allocate(
        &mut self,
        class: usize,
        announce: &mut StoreAnnouncement,
    ) -> Result<(u16, u64), WorkpieceError> {
        if let Some(spot) = self.free.get_mut(&class).and_then(Vec::pop) {
            return Ok(spot);
        }
        let fits = self.segments.last().is_some_and(|s| self.bump + class <= s.map.len());
        if !fits {
            let len = (SEGMENT_HEADER + class).max(self.segment_bytes);
            let fd = create_memfd("smoothie-bench-tiles-segment", len)?;
            seal_size(&fd)?;
            let map = Mapping::new(fd.as_raw_fd(), true)?;
            let index = self.segments.len() as u16;
            map.write(0, &SEGMENT_MAGIC);
            map.write(4, &LAYOUT_VERSION.to_le_bytes());
            map.write(8, &u32::from(index).to_le_bytes());
            map.write(16, &(len as u64).to_le_bytes());
            announce.segments.push((index, fd.as_raw_fd()));
            self.segments.push(Segment { fd, map });
            self.dir.atomic_u32(dir::SEGMENTS).store(u32::from(index) + 1, Ordering::Release);
            self.bump = SEGMENT_HEADER;
        }
        let offset = self.bump;
        self.bump += class;
        Ok(((self.segments.len() - 1) as u16, offset as u64))
    }

    fn entry_base(slot: u32) -> usize {
        dir::ENTRIES + slot as usize * dir::ENTRY
    }

    /// Writes an entry under its seqlock.
    fn write_entry(&self, slot: u32, state: u8, id: &TileId, placed: Option<(u16, u64, u32, u64)>) {
        let base = Self::entry_base(slot);
        let seq = self.dir.atomic_u32(base + entry::SEQ);
        seq.fetch_add(1, Ordering::AcqRel);
        std::sync::atomic::fence(Ordering::Release);
        self.dir.write_atomic_bytes(base + entry::STATE, &[state]);
        self.dir.write_atomic_bytes(base + entry::KEY, &key_bytes(id));
        if let Some((segment, offset, len, version)) = placed {
            self.dir.write_atomic_bytes(base + entry::SEGMENT, &segment.to_le_bytes());
            self.dir.write_atomic_bytes(base + entry::OFFSET, &offset.to_le_bytes());
            self.dir.write_atomic_bytes(base + entry::LEN, &len.to_le_bytes());
            self.dir.write_atomic_bytes(base + entry::VERSION, &version.to_le_bytes());
        }
        std::sync::atomic::fence(Ordering::Release);
        seq.fetch_add(1, Ordering::AcqRel);
    }

    fn free_slot(&self, id: &TileId) -> u32 {
        let mask = self.capacity - 1;
        let mut slot = home_slot(id, self.capacity);
        loop {
            let mut state = [0u8];
            self.dir.read_atomic_bytes(Self::entry_base(slot) + entry::STATE, &mut state);
            if state[0] != entry::LIVE {
                return slot;
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Doubles the directory: a new memfd with every live entry, announced; the old one is marked superseded.
    fn grow(&mut self, announce: &mut StoreAnnouncement) -> Result<(), WorkpieceError> {
        let epoch = self.dir.atomic_u32(dir::WORKPIECE_EPOCH).load(Ordering::Acquire);
        let (fd, map) = new_directory(self.store_id, epoch, self.capacity * 2, self.segment_bytes)?;
        map.atomic_u64(dir::GLOBAL_EPOCH).store(self.global_epoch(), Ordering::Release);
        map.atomic_u64(dir::PUBLICATION_SEQUENCE)
            .store(self.dir.atomic_u64(dir::PUBLICATION_SEQUENCE).load(Ordering::Acquire), Ordering::Release);
        map.atomic_u32(dir::SEGMENTS).store(self.segments.len() as u32, Ordering::Release);
        map.atomic_u64(dir::LATEST_VERSION)
            .store(self.dir.atomic_u64(dir::LATEST_VERSION).load(Ordering::Acquire), Ordering::Release);
        let old = std::mem::replace(&mut self.dir, map);
        let _old_fd = std::mem::replace(&mut self.dir_fd, fd);
        self.capacity *= 2;
        self.used = 0;
        let entries: Vec<(TileId, (u16, u64, usize))> =
            self.placed.iter().map(|(id, p)| (*id, (p.segment, p.offset, p.class))).collect();
        for (id, (segment, offset, _)) in entries {
            let base = dir::ENTRIES + self.placed[&id].slot as usize * dir::ENTRY;
            let mut len = [0u8; 4];
            let mut version = [0u8; 8];
            old.read_atomic_bytes(base + entry::LEN, &mut len);
            old.read_atomic_bytes(base + entry::VERSION, &mut version);
            let slot = self.free_slot(&id);
            self.write_entry(
                slot,
                entry::LIVE,
                &id,
                Some((segment, offset, u32::from_le_bytes(len), u64::from_le_bytes(version))),
            );
            if let Some(p) = self.placed.get_mut(&id) {
                p.slot = slot;
            }
            self.used += 1;
        }
        self.dir.atomic_u32(dir::LIVE).store(self.used, Ordering::Release);
        old.atomic_u32(dir::SUPERSEDED).store(1, Ordering::Release);
        announce.directory = Some(self.dir_fd.as_raw_fd());
        // The old directory's memfd is closed here; readers keep their own mapping until they switch.
        Ok(())
    }

    /// Publishes records and directory entries before committing the workpiece epoch and version.
    /// Returns the descriptors to announce before the batch's `JournalBatch` is sent.
    pub fn publish(
        &mut self,
        updates: &[TileUpdate],
        latest_version: u64,
    ) -> Result<StoreAnnouncement, WorkpieceError> {
        self.dir.atomic_u64(dir::PUBLICATION_SEQUENCE).fetch_or(1, Ordering::AcqRel);
        self.reclaim();
        let mut announce =
            StoreAnnouncement { store_id: self.store_id, directory: None, slots: None, segments: Vec::new() };
        let epoch_now = self.global_epoch();
        for update in updates {
            match &update.record {
                Some(record) => {
                    let class = size_class(record.len().next_multiple_of(RECORD_ALIGN));
                    let (segment, offset) = self.allocate(class, &mut announce)?;
                    self.segments[usize::from(segment)].map.write(offset as usize, record);
                    let placed = Some((segment, offset, record.len() as u32, update.version));
                    if let Some(old) = self.placed.get(&update.id) {
                        let slot = old.slot;
                        self.retired.push((epoch_now, old.class, old.segment, old.offset));
                        self.write_entry(slot, entry::LIVE, &update.id, placed);
                        self.placed.insert(update.id, Placed { segment, offset, class, slot });
                    } else {
                        if (self.used + 1) * 10 > self.capacity * 7 {
                            self.grow(&mut announce)?;
                        }
                        let slot = self.free_slot(&update.id);
                        self.write_entry(slot, entry::LIVE, &update.id, placed);
                        self.used += 1;
                        self.placed.insert(update.id, Placed { segment, offset, class, slot });
                    }
                }
                None => {
                    if let Some(old) = self.placed.remove(&update.id) {
                        self.retired.push((epoch_now, old.class, old.segment, old.offset));
                        self.write_entry(old.slot, entry::TOMBSTONE, &update.id, None);
                    }
                }
            }
        }
        self.dir.atomic_u32(dir::LIVE).store(self.placed.len() as u32, Ordering::Release);
        self.dir.atomic_u32(dir::WORKPIECE_EPOCH).store(self.workpiece_epoch, Ordering::Release);
        self.dir.atomic_u64(dir::LATEST_VERSION).store(latest_version, Ordering::Release);
        self.dir.atomic_u64(dir::GLOBAL_EPOCH).fetch_add(1, Ordering::AcqRel);
        self.dir.atomic_u64(dir::PUBLICATION_SEQUENCE).fetch_add(1, Ordering::Release);
        Ok(announce)
    }
}
