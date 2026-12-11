//! Level-0 confirmation cache for coarse cells (spec 12 section 12.9, plan 12 AR-12).
//!
//! A safety check in a coarse cell needs the level-0 Z rays under the checked body, which the coarse tiles do
//! not hold. Evaluating each such ray with the ray oracle replays every op of the cell for every ray and every
//! check, which made Optimized replays of mill programs minutes long. This cache keeps the level-0 Z rays of
//! small blocks (16 x 16 rays of one cell layer) where checks happen, each valid through one op index, and
//! brings a block up to date by replaying only the ops logged since (op-major: each op is prepared once per
//! block, not once per ray). It also keeps a conservative Z hull per block, so most checks are answered
//! without touching rays:
//!
//! - a block's material is inside its hull as of `through`, plus the boxes of additive ops logged since
//!   (removals never add material), so a pose whose Z range misses that union is clear;
//! - when no additive op reached the block since `through`, the cached rays are a superset of the current
//!   material, so a miss on them is an exact clear without replay;
//! - otherwise the block is replayed to the newest op and tested exactly.
//!
//! The rays come from the same per-ray functions as the tiles and the oracle (`ray_edit.rs`), applied in the
//! same op order with the same lateral filter, so they are bit-identical to `evaluate_ray_at` (tested in
//! `tests/confirm_cache.rs`). The cache holds at most [`MAX_BLOCKS`] blocks (least recently used evicted) and
//! is cleared by every `Reset`; its bytes count toward the resolution memory budget.
use crate::types::{Aabb, Interval, IntervalBuf};
use std::collections::HashMap;

/// Level-0 rays per block side.
pub(crate) const BLOCK_RAYS: u32 = 16;
/// Blocks kept at most (16 x 16 rays each).
pub(crate) const MAX_BLOCKS: usize = 512;

/// A block of level-0 Z rays: rays `bx * 16 ..` by `by * 16 ..` in cell layer `w`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BlockKey {
    /// Block column along X.
    pub bx: u32,
    /// Block row along Y.
    pub by: u32,
    /// Cell layer along Z.
    pub w: i32,
}

/// Cached rays of one block.
#[derive(Debug)]
pub(crate) struct Block {
    /// The rays reflect every op up to and including this index.
    pub through: u64,
    /// `BLOCK_RAYS * BLOCK_RAYS` rays, index `(b - b0) * 16 + (a - a0)`; rays outside the lattice stay empty.
    pub rays: Vec<IntervalBuf>,
    /// Lowest start and highest end of the material along Z (mm from the lattice origin), `None` when empty.
    pub hull: Option<(f64, f64)>,
    last_used: u64,
}

impl Block {
    /// A block holding `rays` as of op `through`.
    pub fn new(through: u64, rays: Vec<IntervalBuf>) -> Self {
        let mut block = Self { through, rays, hull: None, last_used: 0 };
        block.refresh_hull();
        block
    }

    /// Recomputes the hull from the rays.
    pub fn refresh_hull(&mut self) {
        let mut hull: Option<(f64, f64)> = None;
        for ray in &self.rays {
            if let (Some(first), Some(last)) = (ray.first(), ray.last()) {
                let (lo, hi) = (f64::from(first.lo), f64::from(last.hi));
                hull = Some(hull.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
            }
        }
        self.hull = hull;
    }

    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.rays.capacity() * std::mem::size_of::<IntervalBuf>()
            + self
                .rays
                .iter()
                .filter(|r| r.spilled())
                .map(|r| r.capacity() * std::mem::size_of::<Interval>())
                .sum::<usize>()
    }
}

/// The cache: blocks, plus the additive ops since the last reset (for hulls and the superset rule).
#[derive(Debug, Default)]
pub(crate) struct ConfirmCache {
    /// Index of the `Reset` the blocks start from.
    reset: Option<u64>,
    blocks: HashMap<BlockKey, Block>,
    /// Additive ops since `reset`, ascending: index and reach (`None`: everywhere).
    adds: Vec<(u64, Option<Aabb>)>,
    /// Whether `adds` lists every additive op since `reset` (false after a recovery from a poisoned lock:
    /// then every block counts as reached by an add, which only costs replays).
    adds_complete: bool,
    /// Highest world Z any additive op since `reset` reached (`-inf` without one, `+inf` for an unbounded one).
    add_top: f64,
    clock: u64,
}

impl ConfirmCache {
    /// Records a logged op: a `Reset` clears everything, an additive op is remembered.
    pub fn note_op(&mut self, index: u64, reset: bool, additive: bool, reach: Option<Aabb>) {
        if reset {
            self.blocks.clear();
            self.adds.clear();
            self.reset = Some(index);
            self.adds_complete = true;
            self.add_top = f64::NEG_INFINITY;
        } else if additive {
            self.adds.push((index, reach));
            let top = match reach {
                None => f64::INFINITY,
                Some(b) if b.is_empty() => f64::NEG_INFINITY,
                Some(b) => b.max.z,
            };
            self.add_top = self.add_top.max(top);
        }
    }

    /// Makes the cache start from the log's `Reset` at `reset`. Normally a no-op (`note_op` saw that reset);
    /// after a recovery the blocks are dropped and the add list counts as incomplete.
    pub fn rebase(&mut self, reset: u64) {
        if self.reset != Some(reset) {
            self.blocks.clear();
            self.adds.clear();
            self.reset = Some(reset);
            self.adds_complete = false;
            self.add_top = f64::INFINITY;
        }
    }

    /// Highest Z (mm from the lattice origin) material can reach: the top of the initial shapes, `stock_top`,
    /// raised by every additive op since the reset (removals never raise it); infinite when the add list is
    /// incomplete.
    pub fn material_ceiling(&self, stock_top: f64, origin_z: f64) -> f64 {
        if self.adds_complete {
            stock_top.max(self.add_top - origin_z)
        } else {
            f64::INFINITY
        }
    }

    /// The `Reset` the cache starts from.
    pub fn reset(&self) -> Option<u64> {
        self.reset
    }

    /// Whether `key` is cached.
    pub fn contains(&self, key: &BlockKey) -> bool {
        self.blocks.contains_key(key)
    }

    /// Inserts a block, evicting the least recently used one when full.
    pub fn insert(&mut self, key: BlockKey, block: Block) {
        if self.blocks.len() >= MAX_BLOCKS && !self.blocks.contains_key(&key) {
            if let Some(oldest) = self.blocks.iter().min_by_key(|(_, b)| b.last_used).map(|(k, _)| *k) {
                self.blocks.remove(&oldest);
            }
        }
        self.blocks.insert(key, block);
    }

    /// The block `key` (marked as used), when cached.
    pub fn get_mut(&mut self, key: &BlockKey) -> Option<&mut Block> {
        self.clock += 1;
        let clock = self.clock;
        let block = self.blocks.get_mut(key)?;
        block.last_used = clock;
        Some(block)
    }

    /// The Z range (mm from the lattice origin `origin_z`) that additive ops logged after `through` can reach
    /// over the lateral rectangle `[x0, x1] x [y0, y1]`; `None` when none can.
    pub fn adds_after(
        &self,
        through: u64,
        x: (f64, f64),
        y: (f64, f64),
        origin_z: f64,
    ) -> Option<(f64, f64)> {
        if !self.adds_complete {
            return Some((f64::NEG_INFINITY, f64::INFINITY));
        }
        let start = self.adds.partition_point(|(i, _)| *i <= through);
        let mut out: Option<(f64, f64)> = None;
        for (_, reach) in &self.adds[start..] {
            let (lo, hi) = match reach {
                None => (f64::NEG_INFINITY, f64::INFINITY),
                Some(b) if b.is_empty() => continue,
                Some(b) => {
                    if b.max.x < x.0 || b.min.x > x.1 || b.max.y < y.0 || b.min.y > y.1 {
                        continue;
                    }
                    (b.min.z - origin_z, b.max.z - origin_z)
                }
            };
            out = Some(out.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        }
        out
    }

    /// Approximate bytes held.
    pub fn bytes(&self) -> usize {
        self.blocks.values().map(Block::bytes).sum::<usize>()
            + self.blocks.capacity() * std::mem::size_of::<BlockKey>()
            + self.adds.capacity() * std::mem::size_of::<(u64, Option<Aabb>)>()
    }
}
