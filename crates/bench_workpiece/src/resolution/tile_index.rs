//! Per-cell op index (plan 12 AR-04): for every cell, the ascending op indices whose reach meets the cell,
//! delta encoded as LEB128 varints in chunks. Ops that reach more than [`GLOBAL_THRESHOLD`] cells (resets,
//! huge stamps) go to one global list instead, merged in by [`CellIndex::ops`].
use crate::types::CellId;
use std::{collections::HashMap, sync::Arc};

/// An op reaching more cells than this is listed globally.
pub const GLOBAL_THRESHOLD: u64 = 64;
/// Entries per delta chunk.
const CHUNK_ENTRIES: u32 = 4096;

#[derive(Clone, Debug, Default)]
struct Chunk {
    first: u64,
    last: u64,
    count: u32,
    bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
struct CellOps {
    chunks: Vec<Arc<Chunk>>,
    count: u32,
}

fn push_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn read_varint(bytes: &[u8], at: &mut usize) -> u64 {
    let mut v = 0u64;
    let mut shift = 0;
    while let Some(&b) = bytes.get(*at) {
        *at += 1;
        v |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    v
}

impl CellOps {
    fn add(&mut self, index: u64) {
        match self.chunks.last_mut() {
            Some(chunk) if chunk.count < CHUNK_ENTRIES && index > chunk.last => {
                let chunk = Arc::make_mut(chunk);
                push_varint(&mut chunk.bytes, index - chunk.last);
                chunk.last = index;
                chunk.count += 1;
            }
            Some(chunk) if index <= chunk.last => return,
            _ => {
                let mut bytes = Vec::with_capacity(16);
                push_varint(&mut bytes, 0);
                self.chunks.push(Arc::new(Chunk { first: index, last: index, count: 1, bytes }));
            }
        }
        self.count += 1;
    }

    fn collect(&self, from_exclusive: Option<u64>, to_inclusive: u64, out: &mut Vec<u64>) {
        let start = from_exclusive.map_or(0, |f| self.chunks.partition_point(|c| c.last <= f));
        for chunk in &self.chunks[start..] {
            if chunk.first > to_inclusive {
                break;
            }
            // Strictly increasing indices with no gaps need no delta decoding. A live
            // confirmation often asks for just the last edit of a long contiguous run.
            if chunk.last - chunk.first == u64::from(chunk.count - 1) {
                let first = from_exclusive.map_or(chunk.first, |f| chunk.first.max(f.saturating_add(1)));
                out.extend(first..=chunk.last.min(to_inclusive));
                continue;
            }
            let mut at = 0;
            let mut value = chunk.first;
            for k in 0..chunk.count {
                let delta = read_varint(&chunk.bytes, &mut at);
                if k > 0 {
                    value += delta;
                }
                if value > to_inclusive {
                    break;
                }
                if from_exclusive.is_none_or(|f| value > f) {
                    out.push(value);
                }
            }
        }
    }

    fn bytes(&self) -> usize {
        self.chunks.iter().map(|c| c.bytes.capacity() + std::mem::size_of::<Chunk>()).sum::<usize>()
            + std::mem::size_of::<Self>()
    }
}

/// The index of one workpiece.
#[derive(Clone, Debug, Default)]
pub struct CellIndex {
    cells: HashMap<CellId, CellOps>,
    global: CellOps,
    entries: u64,
}

impl CellIndex {
    /// An empty index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lists op `index` in every cell of `cells` (ascending op indices per cell are required: call in log
    /// order), or globally when `cells` is `None` or longer than [`GLOBAL_THRESHOLD`].
    pub fn add(&mut self, index: u64, cells: Option<&[CellId]>) {
        match cells {
            Some(cells) if cells.len() as u64 <= GLOBAL_THRESHOLD => {
                for cell in cells {
                    self.cells.entry(*cell).or_default().add(index);
                    self.entries += 1;
                }
            }
            _ => {
                self.global.add(index);
                self.entries += 1;
            }
        }
    }

    /// Op indices that may touch `cell`, ascending, in `(from_exclusive, to_inclusive]` (`None`: from the
    /// start).
    #[must_use]
    pub fn ops(&self, cell: CellId, from_exclusive: Option<u64>, to_inclusive: u64) -> Vec<u64> {
        let mut out = Vec::new();
        if let Some(ops) = self.cells.get(&cell) {
            ops.collect(from_exclusive, to_inclusive, &mut out);
        }
        let own = out.len();
        self.global.collect(from_exclusive, to_inclusive, &mut out);
        if own > 0 && out.len() > own {
            out.sort_unstable();
            out.dedup();
        }
        out
    }

    /// Ops listed for `cell` (global ops excluded).
    #[must_use]
    pub fn count(&self, cell: CellId) -> u32 {
        self.cells.get(&cell).map_or(0, |c| c.count)
    }

    /// Cells with at least one listed op.
    pub fn cells(&self) -> impl Iterator<Item = &CellId> {
        self.cells.keys()
    }

    /// Entries over all cells.
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.entries
    }

    /// Approximate bytes held.
    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.cells.values().map(CellOps::bytes).sum::<usize>()
            + self.cells.capacity() * (std::mem::size_of::<CellId>() + std::mem::size_of::<CellOps>())
            + self.global.bytes()
    }

    /// Approximate cost of copying the map and chunk handles for inspection.
    pub(crate) fn snapshot_bytes(&self) -> usize {
        let map = self.cells.capacity() * (size_of::<CellId>() + size_of::<CellOps>() + 1);
        let chunks =
            self.cells.values().map(|ops| ops.chunks.len()).sum::<usize>() + self.global.chunks.len();
        map + chunks * size_of::<Arc<Chunk>>()
    }

    /// Forgets everything (workpiece reset or rebuild).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_ranges_preserve_boundaries_across_chunks() {
        let mut ops = CellOps::default();
        for index in 0..9000 {
            ops.add(index);
        }
        ops.add(u64::MAX);
        for (from, to) in [(0, 0), (4094, 4097), (8191, 8194), (8999, u64::MAX), (u64::MAX, u64::MAX)] {
            let mut actual = Vec::new();
            ops.collect(Some(from), to, &mut actual);
            let expected: Vec<_> = (0..9000).chain([u64::MAX]).filter(|&i| i > from && i <= to).collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn ops_equal_a_brute_force_scan() {
        let mut index = CellIndex::new();
        let mut truth: Vec<(u64, Vec<CellId>)> = Vec::new();
        let mut seed = 12345u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            seed >> 33
        };
        for op in 0..20_000u64 {
            let global = next() % 97 == 0;
            let cells: Vec<CellId> = (0..=(next() % 4))
                .map(|_| CellId { x: (next() % 5) as i32, y: (next() % 5) as i32, z: 0 })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            index.add(op, (!global).then_some(cells.as_slice()));
            truth.push((op, if global { Vec::new() } else { cells }));
        }
        let globals: std::collections::BTreeSet<u64> =
            truth.iter().filter(|(_, c)| c.is_empty()).map(|(i, _)| *i).collect();
        for x in 0..5 {
            let cell = CellId { x, y: 2, z: 0 };
            for (from, to) in [(None, 19_999), (Some(100), 5000), (Some(9000), 9100)] {
                let expect: Vec<u64> = truth
                    .iter()
                    .filter(|(i, c)| {
                        (c.contains(&cell) || globals.contains(i)) && *i <= to && from.is_none_or(|f| *i > f)
                    })
                    .map(|(i, _)| *i)
                    .collect();
                assert_eq!(index.ops(cell, from, to), expect, "cell {cell:?} {from:?}..={to}");
            }
        }
        let per_entry = index.memory_bytes() as f64 / index.entries() as f64;
        assert!(per_entry < 8.0, "{per_entry} bytes per entry");
    }
}
