//! Cell and level geometry (plan 12 AR-02): rays per cell edge at a level, engine tiles of a cell, the cell of
//! a tile, nested-lattice membership and the per-cell level table.
//!
//! A cell is a cube of side `256 * p0` from the lattice origin. At level `k` a cell edge holds `256 >> k` rays,
//! split into `max(1, (256 >> k) / 32)` engine tiles per edge; levels 4 to 6 give one short tile of 16, 8 or
//! 4 rays. Ray `(a, b)` at level `k` is ray `(a << k, b << k)` at level 0 and belongs to the cell of that
//! level-0 index (half open: a ray on a cell boundary belongs to the upper cell).
use crate::lattice::LatticeDims;
use crate::types::{Aabb, Axis, CellId, TileId, CELL_RAYS_AT_LEVEL_0, MAX_TILE_EDGE};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};

/// Finest level supported in Part A (negative levels are the probe windows of Part B).
pub const FINEST_LEVEL: i8 = 0;
/// Coarsest supported level.
pub const COARSEST_LEVEL: i8 = 6;

/// Rays per cell edge at `level` (`256 >> k`, at least 4; `256 << -k` below level 0).
#[must_use]
pub fn edge_rays(level: i8) -> u32 {
    let k = i32::from(level);
    if k >= 0 {
        (u32::from(CELL_RAYS_AT_LEVEL_0) >> k.min(31)).max(4)
    } else {
        u32::from(CELL_RAYS_AT_LEVEL_0) << (-k).min(8)
    }
}

/// Engine tiles per cell edge at `level`.
#[must_use]
pub fn tiles_per_cell_edge(level: i8) -> u32 {
    (edge_rays(level) / u32::from(MAX_TILE_EDGE)).max(1)
}

/// Pitch of `level`, mm.
#[must_use]
pub fn pitch_mm(full_pitch_mm: f64, level: i8) -> f64 {
    full_pitch_mm * 2f64.powi(i32::from(level))
}

/// Cell edge, mm.
#[must_use]
pub fn cell_edge_mm(full_pitch_mm: f64) -> f64 {
    full_pitch_mm * f64::from(CELL_RAYS_AT_LEVEL_0)
}

/// The cell holding engine tile `id`.
#[must_use]
pub fn cell_of_tile(id: &TileId) -> CellId {
    // At level 0 there are eight tiles per cell edge. An arithmetic shift is Euclidean
    // division by that power of two, even when the number of tiles no longer fits in i32.
    let shift = (3 - i32::from(id.level)).clamp(0, i32::BITS as i32 - 1);
    let (cu, cv) = (id.u >> shift, id.v >> shift);
    match id.axis {
        Axis::Z => CellId { x: cu, y: cv, z: id.w },
        Axis::X => CellId { x: id.w, y: cu, z: cv },
        Axis::Y => CellId { x: cu, y: id.w, z: cv },
    }
}

/// `(plane a, plane b, along)` cell indices of `cell` for the set `axis`.
#[must_use]
pub fn cell_in_set(axis: Axis, cell: CellId) -> (i32, i32, i32) {
    match axis {
        Axis::Z => (cell.x, cell.y, cell.z),
        Axis::X => (cell.y, cell.z, cell.x),
        Axis::Y => (cell.x, cell.z, cell.y),
    }
}

/// Cell counts along X, Y and Z (every level-0 ray position and every cell layer is inside one).
#[must_use]
pub fn cell_counts(dims: &LatticeDims) -> [u32; 3] {
    let count = |axis: Axis| {
        let rays = dims.rays_along(axis, 0).div_ceil(u32::from(CELL_RAYS_AT_LEVEL_0));
        rays.max(dims.layers(axis) as u32)
    };
    [count(Axis::X), count(Axis::Y), count(Axis::Z)]
}

/// Every engine tile of `cell` at `level`, for the three sets, clipped to the lattice, sorted.
#[must_use]
pub fn tiles_of_cell(dims: &LatticeDims, cell: CellId, level: i8) -> Vec<TileId> {
    let tpc = tiles_per_cell_edge(level) as i32;
    let mut out = Vec::new();
    for axis in Axis::ALL {
        let (ca, cb, w) = cell_in_set(axis, cell);
        if w < 0 || w >= dims.layers(axis) || ca < 0 || cb < 0 {
            continue;
        }
        let (tu, tv) = dims.tile_counts(axis, level);
        for u in ca * tpc..((ca + 1) * tpc).min(tu) {
            for v in cb * tpc..((cb + 1) * tpc).min(tv) {
                out.push(TileId { axis, level, u, v, w });
            }
        }
    }
    out.sort_unstable();
    out
}

/// Whether the level-`from` ray with indices `(i, j)` also exists at the coarser level `to` (`to >= from`).
#[must_use]
pub fn is_ray_in_level(i: i64, j: i64, from: i8, to: i8) -> bool {
    let d = i32::from(to) - i32::from(from);
    if d <= 0 {
        return true;
    }
    // Both indices must be multiples of the power-of-two spacing. The low
    // bits test works for negative coordinates as well.
    let mask = (1i64 << d.min(62)) - 1;
    (i | j) & mask == 0
}

/// Index at level `to` of the ray with index `i` at level `from` (`None` when it does not exist there).
#[must_use]
pub fn ray_index_at(i: i64, from: i8, to: i8) -> Option<i64> {
    let d = i32::from(to) - i32::from(from);
    if d >= 0 {
        let m = 1i64 << d.min(62);
        (i.rem_euclid(m) == 0).then_some(i >> d)
    } else {
        Some(i << (-d).min(62))
    }
}

/// Node index along one axis at `level` for a coordinate (floor to the nearest lower node).
#[must_use]
pub fn node_index(coord: f64, origin: f64, full_pitch_mm: f64, level: i8) -> i64 {
    ((coord - origin) / pitch_mm(full_pitch_mm, level)).floor() as i64
}

/// The box of a cell, part frame, mm.
#[must_use]
pub fn cell_box(dims: &LatticeDims, cell: CellId) -> Aabb {
    let s = dims.cell_side();
    let min = dims.origin + DVec3::new(f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)) * s;
    Aabb { min, max: min + DVec3::splat(s) }
}

/// Centre of a cell, part frame, mm.
#[must_use]
pub fn cell_center(dims: &LatticeDims, cell: CellId) -> DVec3 {
    let b = cell_box(dims, cell);
    (b.min + b.max) * 0.5
}

/// Inclusive cell index range meeting `bbox` (padded by a millionth of the pitch, so a box ending exactly on a
/// cell boundary also lists the upper cell, whose boundary rays it can reach), clipped to the cells of the
/// lattice; `None` when it misses them.
#[must_use]
pub fn cells_meeting(dims: &LatticeDims, bbox: &Aabb) -> Option<(CellId, CellId)> {
    if bbox.is_empty() {
        return None;
    }
    let counts = cell_counts(dims);
    let pad = dims.pitch * 1e-6;
    let side = dims.cell_side();
    let low = (bbox.min - dims.origin - DVec3::splat(pad)) / side;
    let high = (bbox.max - dims.origin + DVec3::splat(pad)) / side;
    let mut a = [0i32; 3];
    let mut b = [0i32; 3];
    for axis in 0..3 {
        let last = f64::from(counts[axis] as i32 - 1);
        let (first, end) = (low[axis].floor().max(0.0), high[axis].floor().min(last));
        if !(first.is_finite() && end.is_finite()) || first > end {
            return None;
        }
        a[axis] = first as i32;
        b[axis] = end as i32;
    }
    Some((CellId { x: a[0], y: a[1], z: a[2] }, CellId { x: b[0], y: b[1], z: b[2] }))
}

/// Number of cells in an inclusive range.
#[must_use]
pub fn range_len(lo: CellId, hi: CellId) -> u64 {
    let n = |a: i32, b: i32| (i64::from(b) - i64::from(a) + 1).max(0) as u64;
    n(lo.x, hi.x) * n(lo.y, hi.y) * n(lo.z, hi.z)
}

/// Every cell of an inclusive range, sorted.
pub fn cells_in_range(lo: CellId, hi: CellId) -> impl Iterator<Item = CellId> {
    (lo.x..=hi.x)
        .flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| CellId { x, y, z })))
}

/// Level of every cell: a default plus the cells that differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellLevels {
    default: i8,
    map: BTreeMap<CellId, i8>,
    in_use: BTreeSet<i8>,
}

impl CellLevels {
    /// Every cell at `default`.
    #[must_use]
    pub fn uniform(default: i8) -> Self {
        Self { default, map: BTreeMap::new(), in_use: BTreeSet::from([default]) }
    }

    /// Builds a sparse table with one pass over the level overrides.
    pub(crate) fn from_exceptions(default: i8, exceptions: impl IntoIterator<Item = (CellId, i8)>) -> Self {
        let map = exceptions.into_iter().filter(|&(_, level)| level != default).collect();
        let mut result = Self { default, map, in_use: BTreeSet::new() };
        result.recount();
        result
    }

    /// Level of `cell`.
    #[must_use]
    pub fn level(&self, cell: CellId) -> i8 {
        if self.map.is_empty() {
            return self.default;
        }
        self.map.get(&cell).copied().unwrap_or(self.default)
    }

    /// Default level.
    #[must_use]
    pub fn default_level(&self) -> i8 {
        self.default
    }

    /// Whether every cell is at the default level.
    #[must_use]
    pub fn is_uniform(&self) -> bool {
        self.map.is_empty()
    }

    /// Sets the level of one cell.
    pub fn set(&mut self, cell: CellId, level: i8) {
        if level == self.default {
            self.map.remove(&cell);
        } else {
            self.map.insert(cell, level);
        }
        self.recount();
    }

    /// Sets every cell to `level`.
    pub fn reset(&mut self, level: i8) {
        *self = Self::uniform(level);
    }

    fn recount(&mut self) {
        self.in_use = self.map.values().copied().collect();
        self.in_use.insert(self.default);
    }

    /// Levels that some cell may have (the default is always listed), ascending.
    pub fn levels_in_use(&self) -> impl Iterator<Item = i8> + '_ {
        self.in_use.iter().copied()
    }

    /// Cells whose level differs from the default, sorted.
    pub fn exceptions(&self) -> impl Iterator<Item = (CellId, i8)> + '_ {
        self.map.iter().map(|(c, l)| (*c, *l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::tile_edge;

    #[test]
    fn shared_rays_match_signed_remainders() {
        let coords = [i64::MIN, -257, -256, -1, 0, 1, 16, 255, 256, 1 << 62, i64::MAX];
        for d in 0..=63 {
            let spacing = 1i64 << d.min(62);
            for i in coords {
                for j in coords {
                    let expected = i.rem_euclid(spacing) == 0 && j.rem_euclid(spacing) == 0;
                    assert_eq!(is_ray_in_level(i, j, 0, d), expected);
                }
            }
        }
    }

    #[test]
    fn edge_ray_table_matches_plan_12_appendix_a() {
        for (k, rays) in [(0, 256), (1, 128), (3, 32), (4, 16), (5, 8), (6, 4), (-1, 512), (-4, 4096)] {
            assert_eq!(edge_rays(k), rays, "level {k}");
        }
        for (k, tiles) in [(0, 8), (1, 4), (2, 2), (3, 1), (4, 1), (6, 1), (-1, 16)] {
            assert_eq!(tiles_per_cell_edge(k), tiles, "level {k}");
        }
        for k in 0..=6 {
            assert_eq!(u32::from(tile_edge(k)) * tiles_per_cell_edge(k), edge_rays(k));
        }
    }

    #[test]
    fn tiles_of_a_cell_map_back_to_it() {
        let dims = LatticeDims::new(DVec3::ZERO, DVec3::new(60.0, 40.0, 30.0), 0.1).expect("dims");
        for level in 0..=6 {
            let cell = CellId { x: 1, y: 1, z: 0 };
            let tiles = tiles_of_cell(&dims, cell, level);
            assert!(!tiles.is_empty());
            assert!(tiles.iter().all(|t| cell_of_tile(t) == cell), "level {level}");
        }
    }

    #[test]
    fn a_point_on_a_cell_boundary_belongs_to_the_upper_cell() {
        let dims = LatticeDims::new(DVec3::ZERO, DVec3::splat(100.0), 0.1).expect("dims");
        assert_eq!(dims.cell_of_point(DVec3::new(25.6, 0.0, 0.0)).x, 1);
        let (lo, hi) =
            cells_meeting(&dims, &Aabb { min: DVec3::ZERO, max: DVec3::new(25.6, 1.0, 1.0) }).expect("cells");
        assert_eq!((lo.x, hi.x), (0, 1), "a box ending on the boundary may reach the upper cell's rays");
    }
}
