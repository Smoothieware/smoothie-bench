//! Byte layout of the shared-memory tile store (spec 04 4.23.2): directory header and entries, reader slots and
//! segment headers, plus the directory hash.
use crate::types::TileId;

/// Directory magic.
pub const DIR_MAGIC: [u8; 4] = *b"SBTS";
/// Reader-slot magic.
pub const SLOTS_MAGIC: [u8; 4] = *b"SBRS";
/// Segment magic.
pub const SEGMENT_MAGIC: [u8; 4] = *b"SBSG";
/// Layout version of all three.
pub const LAYOUT_VERSION: u16 = 2;

/// Directory header field offsets.
pub mod dir {
    /// `u32` workpiece epoch.
    pub const WORKPIECE_EPOCH: usize = 16;
    /// `u32` superseded flag.
    pub const SUPERSEDED: usize = 20;
    /// `u64` reclamation epoch.
    pub const GLOBAL_EPOCH: usize = 24;
    /// `u32` capacity.
    pub const CAPACITY: usize = 32;
    /// `u32` live entries.
    pub const LIVE: usize = 36;
    /// `u32` segment count.
    pub const SEGMENTS: usize = 40;
    /// `u64` segment bytes.
    pub const SEGMENT_BYTES: usize = 48;
    /// `u64` latest workpiece version committed to the directory.
    pub const LATEST_VERSION: usize = 56;
    /// `u64` publication sequence (odd during a batch, including directory growth).
    pub const PUBLICATION_SEQUENCE: usize = 64;
    /// First entry.
    pub const ENTRIES: usize = 4096;
    /// Entry size.
    pub const ENTRY: usize = 48;
}

/// Directory entry field offsets (relative to the entry).
pub mod entry {
    /// `u32` seqlock.
    pub const SEQ: usize = 0;
    /// `u8` state.
    pub const STATE: usize = 4;
    /// Key bytes `axis, level, reserved, u, v, w` (4..20).
    pub const KEY: usize = 5;
    /// `u16` segment.
    pub const SEGMENT: usize = 20;
    /// `u64` offset.
    pub const OFFSET: usize = 24;
    /// `u32` record length.
    pub const LEN: usize = 32;
    /// `u64` tile version.
    pub const VERSION: usize = 40;
    /// Empty slot.
    pub const EMPTY: u8 = 0;
    /// Live slot.
    pub const LIVE: u8 = 1;
    /// Tombstone.
    pub const TOMBSTONE: u8 = 2;
}

/// Reader slots.
pub mod slots {
    /// Slot count.
    pub const COUNT: usize = 16;
    /// First slot.
    pub const FIRST: usize = 64;
    /// Slot size.
    pub const SIZE: usize = 32;
    /// `u32 pid` (0 = free).
    pub const PID: usize = 0;
    /// `u64 active_epoch` (`u64::MAX` = idle).
    pub const ACTIVE: usize = 8;
    /// `u64 heartbeat_ms`.
    pub const HEARTBEAT: usize = 16;
    /// Memfd size.
    pub const MEMFD_LEN: usize = 4096;
}

/// Segment header length.
pub const SEGMENT_HEADER: usize = 64;
/// Record alignment.
pub const RECORD_ALIGN: usize = 64;

/// The 16 key bytes of an entry: `seq` excluded, `state` excluded; `axis, level, reserved, u, v, w`.
#[must_use]
pub fn key_bytes(id: &TileId) -> [u8; 15] {
    let mut out = [0u8; 15];
    out[0] = id.axis.wire();
    out[1] = id.level as u8;
    out[3..7].copy_from_slice(&id.u.to_le_bytes());
    out[7..11].copy_from_slice(&id.v.to_le_bytes());
    out[11..15].copy_from_slice(&id.w.to_le_bytes());
    out
}

/// Home slot of a key in a directory of `capacity` (a power of two).
#[must_use]
pub fn home_slot(id: &TileId, capacity: u32) -> u32 {
    let key = key_bytes(id);
    let hash = xxhash_rust::xxh3::xxh3_64_with_seed(&key, 0x5342_5453);
    (hash & u64::from(capacity - 1)) as u32
}

/// Record slot size class: 256 bytes doubling to 4 KiB, then 4 KiB steps to 256 KiB, then doubling.
#[must_use]
pub fn size_class(len: usize) -> usize {
    let len = len.max(1);
    if len <= 4096 {
        len.next_power_of_two().max(256)
    } else if len <= 256 * 1024 {
        len.div_ceil(4096) * 4096
    } else {
        len.next_power_of_two()
    }
}
