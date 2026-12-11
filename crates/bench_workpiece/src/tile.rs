//! Tile storage (spec 04 4.5, plan 04 WP-08 and WP-09): uniform tiles, dense tiles with a pooled interval
//! arena, compaction, collapse and the tile hull. `TileView` is the read interface shared by engine tiles and
//! decoded store records, so heightfields, meshes and exports are written once.
use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::types::{tile_edge, Interval, RayHead, TileId};

/// Min `lo` and max `hi` over every interval of a tile; `(+inf, -inf)` when empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileHull {
    /// Minimum `lo`.
    pub min: f32,
    /// Maximum `hi`.
    pub max: f32,
}

impl TileHull {
    /// The hull of an empty tile.
    pub const EMPTY: TileHull = TileHull { min: f32::INFINITY, max: f32::NEG_INFINITY };

    /// Whether the hull meets `[lo, hi]`.
    #[must_use]
    pub fn meets(&self, lo: f32, hi: f32) -> bool {
        self.min <= hi && lo <= self.max
    }

    fn extend(&mut self, ray: &[Interval]) {
        if let (Some(first), Some(last)) = (ray.first(), ray.last()) {
            self.min = self.min.min(first.lo);
            self.max = self.max.max(last.hi);
        }
    }
}

/// Read access to a tile's rays, implemented by engine tiles and decoded records.
pub trait TileView {
    /// The tile id.
    fn id(&self) -> TileId;
    /// The tile version.
    fn version(&self) -> u64;
    /// Edge in rays.
    fn edge(&self) -> u16 {
        tile_edge(self.id().level)
    }
    /// The live intervals of in-tile ray `index`, or `None` when the ray is absent.
    fn ray(&self, index: usize) -> Option<&[Interval]>;
    /// The tile hull.
    fn hull(&self) -> TileHull;
}

/// A tile whose rays are stored individually.
#[derive(Clone, Debug, PartialEq)]
pub struct DenseTile {
    /// One head per ray, `edge * edge`.
    pub heads: Box<[RayHead]>,
    /// Interval arena; rays own `[offset, offset + cap)`.
    pub pool: Vec<Interval>,
    /// Sum of the heads' `len`.
    pub live: u32,
    /// Slots abandoned by growth (their capacity).
    pub dead: u32,
}

impl DenseTile {
    /// A dense tile with every present ray holding `content`; `present(index)` says which rays exist.
    pub fn filled(edge: u16, content: &[Interval], present: &dyn Fn(usize) -> bool) -> Self {
        let count = usize::from(edge) * usize::from(edge);
        let cap = content.len().max(1);
        let mut heads = Vec::with_capacity(count);
        let mut pool = Vec::with_capacity(count * cap);
        let mut live = 0;
        for index in 0..count {
            if !present(index) {
                heads.push(RayHead::ABSENT);
                continue;
            }
            let offset = pool.len() as u32;
            pool.extend_from_slice(content);
            pool.resize(pool.len() + (cap - content.len()), Interval::new(0.0, 0.0, 0, 0, 0));
            heads.push(RayHead { offset, len: content.len() as u16, cap: cap as u16 });
            live += content.len() as u32;
        }
        Self { heads: heads.into_boxed_slice(), pool, live, dead: 0 }
    }

    /// `filled` with every ray present and the slack `compact` gives (one spare slot): a uniform tile made
    /// dense for an edit, whose first cut usually splits rays in two, writes them in place instead of moving
    /// them to the end of the pool.
    #[must_use]
    pub fn filled_for_edit(edge: u16, content: &[Interval]) -> Self {
        let count = usize::from(edge) * usize::from(edge);
        let len = content.len();
        let cap = if len <= 3 { len + 1 } else { len };
        let mut pool = Vec::with_capacity(count * cap);
        let mut heads = Vec::with_capacity(count);
        for index in 0..count {
            heads.push(RayHead { offset: (index * cap) as u32, len: len as u16, cap: cap as u16 });
            pool.extend_from_slice(content);
            pool.resize(pool.len() + (cap - len), Interval::new(0.0, 0.0, 0, 0, 0));
        }
        Self { heads: heads.into_boxed_slice(), pool, live: (count * len) as u32, dead: 0 }
    }

    /// The live intervals of ray `index` (empty for an absent ray).
    #[must_use]
    pub fn ray(&self, index: usize) -> &[Interval] {
        let head = self.heads[index];
        if !head.present() {
            return &[];
        }
        &self.pool[head.offset as usize..head.offset as usize + usize::from(head.len)]
    }

    /// Replaces ray `index` with `data`: in place when it fits the capacity, else appended with capacity
    /// `next_pow2(len)` (at least 2), the old slots becoming dead. Refuses (ray unchanged) beyond `max_len`.
    pub fn write_ray(
        &mut self,
        index: usize,
        data: &[Interval],
        max_len: usize,
    ) -> Result<(), WorkpieceError> {
        if data.len() > max_len || data.len() > usize::from(u16::MAX) {
            return Err(WorkpieceError::RayIntervalLimit(data.len()));
        }
        let head = self.heads[index];
        debug_assert!(head.present(), "write to an absent ray");
        let start = if usize::from(head.cap) >= data.len() {
            head.offset as usize
        } else {
            let cap = data.len().next_power_of_two().max(2);
            self.dead += u32::from(head.cap);
            let offset = self.pool.len();
            self.pool.resize(offset + cap, Interval::new(0.0, 0.0, 0, 0, 0));
            self.heads[index].offset = offset as u32;
            self.heads[index].cap = cap as u16;
            offset
        };
        self.pool[start..start + data.len()].copy_from_slice(data);
        self.live = self.live - u32::from(head.len) + data.len() as u32;
        self.heads[index].len = data.len() as u16;
        Ok(())
    }

    /// Whether the dead slots justify a compaction.
    #[must_use]
    pub fn needs_compaction(&self) -> bool {
        self.dead > self.live / 2 + 256
    }

    /// Rewrites the pool in ray order with `cap = len` (+1 slack for `len <= 3`).
    pub fn compact(&mut self) {
        let mut pool = Vec::with_capacity(self.live as usize + self.heads.len());
        for head in &mut self.heads {
            if !head.present() {
                continue;
            }
            let from = head.offset as usize;
            let len = usize::from(head.len);
            let cap = if len <= 3 { len + 1 } else { len };
            head.offset = pool.len() as u32;
            head.cap = cap as u16;
            pool.extend_from_slice(&self.pool[from..from + len]);
            pool.resize(pool.len() + (cap - len), Interval::new(0.0, 0.0, 0, 0, 0));
        }
        self.pool = pool;
        self.dead = 0;
    }

    /// Bytes held by this tile.
    #[must_use]
    pub fn byte_size(&self) -> usize {
        self.heads.len() * std::mem::size_of::<RayHead>()
            + self.pool.capacity() * std::mem::size_of::<Interval>()
    }
}

/// Tile content.
#[derive(Clone, Debug, PartialEq)]
pub enum TileState {
    /// Every ray is present and identical: empty (`None`) or exactly one interval.
    Uniform(Option<Interval>),
    /// Rays stored individually.
    Dense(DenseTile),
}

/// One engine tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Id.
    pub id: TileId,
    /// Version of the last change (from the workpiece-wide counter).
    pub version: u64,
    /// All op-log entries with an index up to this one are reflected.
    pub applied_op_index: u64,
    /// Content.
    pub state: TileState,
    /// Cached hull, refreshed after every edit.
    pub hull: TileHull,
}

impl Tile {
    /// A uniform tile.
    #[must_use]
    pub fn uniform(id: TileId, content: Option<Interval>, version: u64) -> Self {
        let hull = content.map_or(TileHull::EMPTY, |iv| TileHull { min: iv.lo, max: iv.hi });
        Self { id, version, applied_op_index: 0, state: TileState::Uniform(content), hull }
    }

    /// Edge in rays.
    #[must_use]
    pub fn edge(&self) -> u16 {
        tile_edge(self.id.level)
    }

    /// Converts a uniform tile to dense form (no-op when dense).
    pub fn ensure_dense(&mut self) {
        if let TileState::Uniform(content) = self.state {
            let slice: &[Interval] = content.as_slice();
            self.state = TileState::Dense(DenseTile::filled_for_edit(self.edge(), slice));
        }
    }

    /// Converts back to uniform when every ray is present and equals ray 0 bitwise with at most one interval;
    /// tiles with absent rays never collapse (absent rays would otherwise appear as material). Returns whether
    /// it collapsed.
    pub fn try_collapse(&mut self) -> bool {
        let Some(content) = self.collapse_content() else { return false };
        self.state = TileState::Uniform(content.first().copied());
        true
    }

    pub(crate) fn collapse_content(&self) -> Option<&[Interval]> {
        let TileState::Dense(dense) = &self.state else { return None };
        if dense.heads.is_empty() || dense.heads.iter().any(|h| !h.present()) {
            return None;
        }
        let first = dense.ray(0);
        if first.len() > 1 {
            return None;
        }
        let same = (1..dense.heads.len()).all(|i| {
            let ray = dense.ray(i);
            ray.len() == first.len() && ray.iter().zip(first).all(|(a, b)| a.bits_eq(b))
        });
        same.then_some(first)
    }

    /// `try_collapse`, first comparing ray `hint` (a ray the edit changed) with ray 0: a changed tile rarely
    /// collapses, and that one comparison usually settles it. Same result as `try_collapse`.
    pub fn try_collapse_hinted(&mut self, hint: Option<usize>) -> bool {
        if let (Some(index), TileState::Dense(dense)) = (hint, &self.state) {
            let (first, ray) = (dense.ray(0), dense.ray(index));
            let equal = ray.len() == first.len() && ray.iter().zip(first).all(|(a, b)| a.bits_eq(b));
            if !equal || first.len() > 1 || !dense.heads[index].present() || !dense.heads[0].present() {
                return false;
            }
        }
        self.try_collapse()
    }

    /// `refresh_hull` for a tile whose intervals all lie in `layer` (`f32` bounds of the tile's layer): stops
    /// scanning once the hull spans the whole layer, which no further ray can widen. Same result.
    pub fn refresh_hull_within(&mut self, layer: (f32, f32)) {
        let TileState::Dense(dense) = &self.state else { return self.refresh_hull() };
        let mut hull = TileHull::EMPTY;
        for index in 0..dense.heads.len() {
            hull.extend(dense.ray(index));
            if hull.min <= layer.0 && hull.max >= layer.1 {
                break;
            }
        }
        self.hull = hull;
    }

    /// Recomputes the hull from the content.
    pub fn refresh_hull(&mut self) {
        let mut hull = TileHull::EMPTY;
        match &self.state {
            TileState::Uniform(content) => {
                if let Some(iv) = content {
                    hull = TileHull { min: iv.lo, max: iv.hi };
                }
            }
            TileState::Dense(dense) => {
                for index in 0..dense.heads.len() {
                    hull.extend(dense.ray(index));
                }
            }
        }
        self.hull = hull;
    }

    /// Whether the tile holds no material at all (and so need not be stored).
    #[must_use]
    pub fn is_default_empty(&self) -> bool {
        match &self.state {
            TileState::Uniform(content) => content.is_none(),
            TileState::Dense(dense) => dense.live == 0 && dense.heads.iter().all(RayHead::present),
        }
    }

    /// Bytes held by this tile (approximate, for `memory_bytes`).
    #[must_use]
    pub fn byte_size(&self) -> usize {
        64 + match &self.state {
            TileState::Uniform(_) => 0,
            TileState::Dense(dense) => dense.byte_size(),
        }
    }

    /// Number of live intervals.
    #[must_use]
    pub fn live_intervals(&self) -> u64 {
        match &self.state {
            TileState::Uniform(content) => {
                u64::from(content.is_some()) * u64::from(self.edge()) * u64::from(self.edge())
            }
            TileState::Dense(dense) => u64::from(dense.live),
        }
    }
}

impl TileView for Tile {
    fn id(&self) -> TileId {
        self.id
    }

    fn version(&self) -> u64 {
        self.version
    }

    fn ray(&self, index: usize) -> Option<&[Interval]> {
        match &self.state {
            TileState::Uniform(content) => Some(content.as_ref().map_or(&[], std::slice::from_ref)),
            TileState::Dense(dense) => dense.heads[index].present().then(|| dense.ray(index)),
        }
    }

    fn hull(&self) -> TileHull {
        self.hull
    }
}

/// A fresh tile holding `content` in every present ray: uniform when every ray exists, else dense with the
/// absent rays marked.
#[must_use]
pub fn fresh_tile(
    dims: &LatticeDims,
    id: TileId,
    content: Option<crate::types::Interval>,
    version: u64,
) -> Tile {
    let edge = crate::types::tile_edge(id.level);
    let all_present = {
        let (na, nb) = dims.ray_counts(id.axis, id.level);
        let e = u32::from(edge);
        (id.u as u32 + 1) * e <= na && (id.v as u32 + 1) * e <= nb
    };
    if all_present {
        return Tile::uniform(id, content, version);
    }
    let present = |index: usize| {
        let (a, b) = LatticeDims::ray_of_tile(&id, index);
        dims.ray_present(id.axis, id.level, a, b)
    };
    let slice: &[crate::types::Interval] = content.as_slice();
    let mut tile = Tile::uniform(id, None, version);
    tile.state = TileState::Dense(DenseTile::filled(edge, slice, &present));
    tile.refresh_hull();
    tile
}
