//! Tile store reader (spec 04 4.23.2, plan 04 WP-34): runs in main. Readers claim a slot, publish the
//! `global_epoch` they read under, look tiles up through the directory seqlocks and copy records out; a copy is
//! valid when the entry's seqlock and version are unchanged after it. Readers never write records.
use super::layout::{
    dir, entry, home_slot, key_bytes, slots, DIR_MAGIC, LAYOUT_VERSION, SEGMENT_MAGIC, SLOTS_MAGIC,
};
use super::map::{dup_fd, Mapping};
use crate::error::WorkpieceError;
use crate::types::{Axis, TileId};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::atomic::Ordering;

/// A published entry: where the tile's record is and which version it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    /// Segment index.
    pub segment: u16,
    /// Byte offset in the segment.
    pub offset: u64,
    /// Record length.
    pub len: u32,
    /// Tile version.
    pub version: u64,
}

/// A completed directory publication. Compare two stamps around a lookup to confirm an absence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorePublication {
    /// Store identifier of the publishing simulator.
    pub store_id: u64,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Workpiece version in this publication, including edits that affect no allocated tile.
    pub version: u64,
    sequence: u64,
}

/// A reader of one tile store.
#[derive(Debug)]
pub struct StoreReader {
    store_id: u64,
    dir: Mapping,
    _dir_fd: OwnedFd,
    slots: Mapping,
    _slots_fd: OwnedFd,
    slot: usize,
    segments: Vec<Option<(OwnedFd, Mapping)>>,
}

const SEQLOCK_ATTEMPTS: usize = 8;

fn check_magic(map: &Mapping, magic: [u8; 4]) -> Result<u64, WorkpieceError> {
    let mut head = [0u8; 16];
    map.read(0, &mut head);
    if head[..4] != magic || u16::from_le_bytes([head[4], head[5]]) != LAYOUT_VERSION {
        return Err(WorkpieceError::Store("store layout mismatch".into()));
    }
    Ok(u64::from_le_bytes(head[8..16].try_into().unwrap_or_default()))
}

/// Duplicated descriptors for an independent read-only reader in another process.
#[derive(Debug)]
pub struct StoreDescriptors {
    /// Descriptor of the current directory.
    pub directory: OwnedFd,
    /// Descriptor of the reader slots.
    pub slots: OwnedFd,
    /// Index and descriptor of each mapped segment.
    pub segments: Vec<(u16, OwnedFd)>,
    /// Store identity.
    pub id: u64,
    /// Workpiece epoch at export.
    pub epoch: u32,
}

impl StoreReader {
    /// Opens a store from its directory and reader-slot descriptors (duplicated; the caller keeps its own) and
    /// claims a free reader slot for this process.
    pub fn open(directory: RawFd, slot_fd: RawFd) -> Result<Self, WorkpieceError> {
        let dir_fd = dup_fd(directory)?;
        let slots_fd = dup_fd(slot_fd)?;
        let dir_map = Mapping::new(dir_fd.as_raw_fd(), false)?;
        let slot_map = Mapping::new(slots_fd.as_raw_fd(), true)?;
        let store_id = check_magic(&dir_map, DIR_MAGIC)?;
        if check_magic(&slot_map, SLOTS_MAGIC)? != store_id {
            return Err(WorkpieceError::Store("reader slots belong to another store".into()));
        }
        let pid = std::process::id();
        let slot = (0..slots::COUNT)
            .find(|&i| {
                slot_map
                    .atomic_u32(slots::FIRST + i * slots::SIZE + slots::PID)
                    .compare_exchange(0, pid, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            })
            .ok_or_else(|| WorkpieceError::Store("no free reader slot".into()))?;
        Ok(Self {
            store_id,
            dir: dir_map,
            _dir_fd: dir_fd,
            slots: slot_map,
            _slots_fd: slots_fd,
            slot,
            segments: Vec::new(),
        })
    }

    /// Duplicate current mappings while the caller owns the reader lock.
    #[allow(clippy::used_underscore_binding)] // Stored descriptors also keep the mappings alive.
    pub fn descriptors(&self) -> Result<StoreDescriptors, WorkpieceError> {
        let segments = self
            .segments
            .iter()
            .enumerate()
            .filter_map(|(index, segment)| {
                segment.as_ref().map(|(fd, _)| dup_fd(fd.as_raw_fd()).map(|dup| (index as u16, dup)))
            })
            .collect::<Result<_, _>>()?;
        Ok(StoreDescriptors {
            directory: dup_fd(self._dir_fd.as_raw_fd())?,
            slots: dup_fd(self._slots_fd.as_raw_fd())?,
            segments,
            id: self.store_id,
            epoch: self.workpiece_epoch(),
        })
    }

    /// Store id.
    #[must_use]
    pub fn store_id(&self) -> u64 {
        self.store_id
    }

    /// Whether this reader already maps a segment of its current store.
    pub fn has_segment(&self, index: u16) -> bool {
        self.segments.get(usize::from(index)).is_some_and(Option::is_some)
    }

    /// Maps a newly announced segment.
    pub fn add_segment(&mut self, index: u16, fd: RawFd) -> Result<(), WorkpieceError> {
        let owned = dup_fd(fd)?;
        let map = Mapping::new(owned.as_raw_fd(), false)?;
        check_magic(&map, SEGMENT_MAGIC)?;
        let index = usize::from(index);
        if self.segments.len() <= index {
            self.segments.resize_with(index + 1, || None);
        }
        self.segments[index] = Some((owned, map));
        Ok(())
    }

    /// Switches to a grown directory (announced with a new descriptor).
    #[allow(clippy::used_underscore_binding)] // the descriptor is only kept alive, never read
    pub fn replace_directory(&mut self, directory: RawFd) -> Result<(), WorkpieceError> {
        let owned = dup_fd(directory)?;
        let map = Mapping::new(owned.as_raw_fd(), false)?;
        if check_magic(&map, DIR_MAGIC)? != self.store_id {
            return Err(WorkpieceError::Store("directory belongs to another store".into()));
        }
        self.dir = map;
        self._dir_fd = owned;
        Ok(())
    }

    /// Whether the writer replaced this directory by a larger one not yet announced to us.
    #[must_use]
    pub fn superseded(&self) -> bool {
        self.dir.atomic_u32(dir::SUPERSEDED).load(Ordering::Acquire) != 0
    }

    /// Workpiece epoch of the store.
    #[must_use]
    pub fn workpiece_epoch(&self) -> u32 {
        self.dir.atomic_u32(dir::WORKPIECE_EPOCH).load(Ordering::Acquire)
    }

    /// Latest published workpiece version in this epoch.
    #[must_use]
    pub fn latest_version(&self) -> u64 {
        self.dir.atomic_u64(dir::LATEST_VERSION).load(Ordering::Acquire)
    }

    /// Returns a coherent stamp when a publication is complete and the directory is current.
    #[must_use]
    pub fn publication(&self) -> Option<StorePublication> {
        let sequence = self.dir.atomic_u64(dir::PUBLICATION_SEQUENCE);
        let before = sequence.load(Ordering::Acquire);
        if before % 2 == 1 || self.superseded() {
            return None;
        }
        let stamp = StorePublication {
            store_id: self.store_id,
            epoch: self.workpiece_epoch(),
            version: self.latest_version(),
            sequence: before,
        };
        std::sync::atomic::fence(Ordering::Acquire);
        (sequence.load(Ordering::Acquire) == before).then_some(stamp)
    }

    /// Live tile count.
    #[must_use]
    pub fn live(&self) -> u32 {
        self.dir.atomic_u32(dir::LIVE).load(Ordering::Acquire)
    }

    fn slot_base(&self) -> usize {
        slots::FIRST + self.slot * slots::SIZE
    }

    /// Runs `read` while this reader is registered at the current `global_epoch`: records replaced after that
    /// epoch stay untouched until the reader goes idle again.
    pub fn with_epoch<T>(&self, read: impl FnOnce(&Self) -> T) -> T {
        let active = self.slots.atomic_u64(self.slot_base() + slots::ACTIVE);
        let epoch = self.dir.atomic_u64(dir::GLOBAL_EPOCH).load(Ordering::Acquire);
        active.store(epoch, Ordering::SeqCst);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        self.slots.atomic_u64(self.slot_base() + slots::HEARTBEAT).store(now, Ordering::Release);
        let result = read(self);
        active.store(u64::MAX, Ordering::SeqCst);
        result
    }

    /// Reads the fields of directory entry `slot` under its sequence lock.
    fn stable_entry(&self, slot: u32) -> Result<[u8; dir::ENTRY], WorkpieceError> {
        let base = dir::ENTRIES + slot as usize * dir::ENTRY;
        let seq = self.dir.atomic_u32(base + entry::SEQ);
        for _ in 0..SEQLOCK_ATTEMPTS {
            let before = seq.load(Ordering::Acquire);
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let mut raw = [0u8; dir::ENTRY];
            self.dir.read_atomic_bytes(base + entry::STATE, &mut raw[entry::STATE..]);
            std::sync::atomic::fence(Ordering::Acquire);
            if seq.load(Ordering::Acquire) == before {
                return Ok(raw);
            }
        }
        Err(WorkpieceError::TileBusy(slot))
    }

    /// Looks up a tile. `Ok(None)` means the probe chain proved it absent.
    ///
    /// # Errors
    /// A directory slot on the probe chain stayed busy.
    pub fn lookup(&self, id: &TileId) -> Result<Option<EntryInfo>, WorkpieceError> {
        let capacity = self.dir.atomic_u32(dir::CAPACITY).load(Ordering::Acquire);
        if capacity == 0 {
            return Ok(None);
        }
        let key = key_bytes(id);
        let mut slot = home_slot(id, capacity);
        for _ in 0..capacity {
            let raw = self.stable_entry(slot)?;
            let state = raw[entry::STATE];
            if state == entry::EMPTY {
                return Ok(None);
            }
            if state == entry::LIVE && raw[entry::KEY..entry::KEY + 15] == key {
                return Ok(Some(entry_info(&raw)));
            }
            slot = (slot + 1) & (capacity - 1);
        }
        Ok(None)
    }

    /// Every live entry with its tile id, in directory order (call inside `with_epoch`).
    ///
    /// # Errors
    /// A slot stayed busy, or a live entry had an invalid axis.
    pub fn entries(&self) -> Result<Vec<(TileId, EntryInfo)>, WorkpieceError> {
        let capacity = self.dir.atomic_u32(dir::CAPACITY).load(Ordering::Acquire);
        let mut items = Vec::new();
        for slot in 0..capacity {
            let raw = self.stable_entry(slot)?;
            if raw[entry::STATE] != entry::LIVE {
                continue;
            }
            let key = &raw[entry::KEY..entry::KEY + 15];
            let int = |at: usize| i32::from_le_bytes([key[at], key[at + 1], key[at + 2], key[at + 3]]);
            let axis = Axis::from_wire(key[0]).ok_or_else(|| {
                WorkpieceError::Store(format!("invalid tile axis in directory slot {slot}"))
            })?;
            let id = TileId { axis, level: key[1] as i8, u: int(3), v: int(7), w: int(11) };
            items.push((id, entry_info(&raw)));
        }
        Ok(items)
    }

    /// Copies a tile's record out (call inside `with_epoch`). `Ok(None)`: not published.
    pub fn read_record(&self, id: &TileId) -> Result<Option<(EntryInfo, Vec<u8>)>, WorkpieceError> {
        let Some(info) = self.lookup(id)? else { return Ok(None) };
        let map = self
            .segments
            .get(usize::from(info.segment))
            .and_then(Option::as_ref)
            .map(|(_, m)| m)
            .ok_or_else(|| WorkpieceError::Store(format!("segment {} not announced", info.segment)))?;
        let offset = usize::try_from(info.offset)
            .map_err(|_| WorkpieceError::Store("tile offset is outside the segment".into()))?;
        if offset.checked_add(info.len as usize).is_none_or(|end| end > map.len()) {
            return Err(WorkpieceError::Store("tile record is outside the segment".into()));
        }
        let mut out = vec![0u8; info.len as usize];
        map.read(offset, &mut out);
        Ok(Some((info, out)))
    }
}

/// Decodes the location fields of a directory entry (little-endian).
fn entry_info(raw: &[u8; dir::ENTRY]) -> EntryInfo {
    let le = |r: std::ops::Range<usize>| raw[r].iter().rev().fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
    EntryInfo {
        segment: le(entry::SEGMENT..entry::SEGMENT + 2) as u16,
        offset: le(entry::OFFSET..entry::OFFSET + 8),
        len: le(entry::LEN..entry::LEN + 4) as u32,
        version: le(entry::VERSION..entry::VERSION + 8),
    }
}

impl Drop for StoreReader {
    fn drop(&mut self) {
        let base = self.slot_base();
        self.slots.atomic_u64(base + slots::ACTIVE).store(u64::MAX, Ordering::Release);
        self.slots.atomic_u32(base + slots::PID).store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shm::layout::SEGMENT_HEADER;
    use crate::shm::map::create_memfd;
    use crate::shm::record::{decode_header, decode_record};
    use crate::shm::surface::{build_heightfield, HeightfieldRegion};

    #[test]
    fn reads_and_extracts_surface_without_engine() {
        let bytes = include_bytes!("../../../../fixtures/formats/sbtl_v2_uniform.bin");
        let header = decode_header(bytes).expect("valid tile header");
        let directory = create_memfd("reader-test-directory", dir::ENTRIES + dir::ENTRY).unwrap();
        let slots = create_memfd("reader-test-slots", slots::MEMFD_LEN).unwrap();
        let segment = create_memfd("reader-test-segment", SEGMENT_HEADER + bytes.len()).unwrap();
        for (fd, magic) in [(&directory, DIR_MAGIC), (&slots, SLOTS_MAGIC), (&segment, SEGMENT_MAGIC)] {
            let map = Mapping::new(fd.as_raw_fd(), true).unwrap();
            map.write(0, &magic);
            map.write(4, &LAYOUT_VERSION.to_le_bytes());
        }

        let map = Mapping::new(directory.as_raw_fd(), true).unwrap();
        map.write(dir::CAPACITY, &1u32.to_le_bytes());
        map.write(dir::ENTRIES + entry::STATE, &[entry::LIVE]);
        map.write(dir::ENTRIES + entry::KEY, &key_bytes(&header.id));
        map.write(dir::ENTRIES + entry::OFFSET, &(SEGMENT_HEADER as u64).to_le_bytes());
        map.write(dir::ENTRIES + entry::LEN, &(bytes.len() as u32).to_le_bytes());
        map.write(dir::ENTRIES + entry::VERSION, &header.version.to_le_bytes());
        Mapping::new(segment.as_raw_fd(), true).unwrap().write(SEGMENT_HEADER, bytes);

        let mut reader = StoreReader::open(directory.as_raw_fd(), slots.as_raw_fd()).unwrap();
        reader.add_segment(0, segment.as_raw_fd()).unwrap();
        let (info, record) = reader.with_epoch(|reader| reader.read_record(&header.id).unwrap().unwrap());
        assert_eq!(info.version, header.version);
        let tile = decode_record(&record).unwrap();
        // The uniform fixture covers tile (1, 1) on the level-0 lattice.
        let region = HeightfieldRegion {
            a0: 32,
            b0: 32,
            width: 2,
            height: 2,
            level: 0,
            pitch_mm: 0.25,
            origin: [0.0; 3],
        };
        let heightfield = build_heightfield(&[&tile], &region, header.epoch);
        assert_eq!(heightfield.top, vec![4.0; 4]);
        assert_eq!(heightfield.bottom, vec![0.0; 4]);
    }
}
