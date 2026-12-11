//! Lattice maths (spec 04 4.4): the nested level lattices, ray positions, tiles, cells and cell layers.
//!
//! Level `k` has pitch `p_k = p0 * 2^k`; ray `(a, b)` at level `k` is ray `(a << k, b << k)` at level 0. A ray is
//! present when its lattice position lies inside the bounds; along the ray, storage is split into cell layers
//! of side `S = 256 * p0`.
use crate::error::WorkpieceError;
use crate::types::{tile_edge, Axis, CellId, TileId, CELL_RAYS_AT_LEVEL_0};
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// Largest accepted bounds dimension, mm.
pub const MAX_BOUNDS_MM: f64 = 2000.0;
/// Largest accepted lattice node count.
pub const MAX_LATTICE_NODES: f64 = 4.0e10;
/// Tolerance used when rounding coordinates to ray indices.
const INDEX_EPS: f64 = 1e-9;

/// Dimensions of the level-0 lattice of one workpiece.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatticeDims {
    /// Lattice origin (`bounds_min`), mm.
    pub origin: DVec3,
    /// Bounds extent `bounds_max - bounds_min`, mm.
    pub extent: DVec3,
    /// Full (level 0) pitch, mm.
    pub pitch: f64,
}

/// Inclusive ray index ranges on the plane of one set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RayRect {
    /// First ray along the first plane axis.
    pub a0: u32,
    /// Last ray along the first plane axis (inclusive).
    pub a1: u32,
    /// First ray along the second plane axis.
    pub b0: u32,
    /// Last ray along the second plane axis (inclusive).
    pub b1: u32,
}

impl LatticeDims {
    /// Validates the bounds and pitch (`WP_PITCH_OUT_OF_RANGE`, `WP_BOUNDS_TOO_LARGE`, `WP_LATTICE_TOO_BIG`).
    pub fn new(bounds_min: DVec3, bounds_max: DVec3, pitch: f64) -> Result<Self, WorkpieceError> {
        if !(0.01..=1.0).contains(&pitch) || !pitch.is_finite() {
            return Err(WorkpieceError::PitchOutOfRange(pitch));
        }
        let extent = bounds_max - bounds_min;
        if !extent.is_finite() || extent.min_element() <= 0.0 || !bounds_min.is_finite() {
            return Err(WorkpieceError::BoundsTooLarge(format!(
                "bounds {bounds_min} .. {bounds_max} are empty"
            )));
        }
        if extent.max_element() > MAX_BOUNDS_MM {
            return Err(WorkpieceError::BoundsTooLarge(format!(
                "dimension {} mm exceeds {MAX_BOUNDS_MM} mm",
                extent.max_element()
            )));
        }
        let dims = Self { origin: bounds_min, extent, pitch };
        let nodes: f64 = Axis::ALL.iter().map(|&a| f64::from(dims.rays_along(a, 0))).product();
        if nodes > MAX_LATTICE_NODES {
            return Err(WorkpieceError::LatticeTooBig(nodes));
        }
        Ok(dims)
    }

    /// Pitch of level `k`: `p0 * 2^k`.
    #[must_use]
    pub fn pitch_at(&self, level: i8) -> f64 {
        // Level 0 is the per-ray hot path; `pitch * 2^0` is `pitch` exactly.
        if level == 0 {
            return self.pitch;
        }
        self.pitch * 2.0_f64.powi(i32::from(level))
    }

    /// Cell side `S = 256 * p0`, mm.
    #[must_use]
    pub fn cell_side(&self) -> f64 {
        self.pitch * f64::from(CELL_RAYS_AT_LEVEL_0)
    }

    /// Bounds extent along `axis`, mm.
    #[must_use]
    pub fn extent_along(&self, axis: Axis) -> f64 {
        axis.coord(self.extent)
    }

    /// Number of ray positions along the coordinate axis `axis` at `level`: lattice positions `0, p_k, ...`
    /// up to the bounds extent (inclusive, within 1e-9).
    #[must_use]
    pub fn rays_along(&self, axis: Axis, level: i8) -> u32 {
        let n = (self.extent_along(axis) / self.pitch_at(level) + INDEX_EPS).floor();
        n as u32 + 1
    }

    /// Ray counts `(along a, along b)` of the set `axis` at `level`.
    #[must_use]
    pub fn ray_counts(&self, axis: Axis, level: i8) -> (u32, u32) {
        let (pa, pb) = axis.plane_axes();
        (self.rays_along(pa, level), self.rays_along(pb, level))
    }

    /// Cell layers along the ray axis.
    #[must_use]
    pub fn layers(&self, axis: Axis) -> i32 {
        ((self.extent_along(axis) / self.cell_side()) - INDEX_EPS).ceil().max(1.0) as i32
    }

    /// `[w*S, (w+1)*S)` along the ray axis, mm from the origin.
    #[must_use]
    pub fn layer_bounds(&self, w: i32) -> (f64, f64) {
        let s = self.cell_side();
        (f64::from(w) * s, f64::from(w + 1) * s)
    }

    /// The layer holding coordinate `c` (mm from the origin along the ray), clamped to the lattice.
    #[must_use]
    pub fn layer_of(&self, axis: Axis, c: f64) -> i32 {
        ((c / self.cell_side()).floor() as i32).clamp(0, self.layers(axis) - 1)
    }

    /// Tile counts `(along u, along v)` of the set `axis` at `level`.
    #[must_use]
    pub fn tile_counts(&self, axis: Axis, level: i8) -> (i32, i32) {
        let edge = u32::from(tile_edge(level));
        let (na, nb) = self.ray_counts(axis, level);
        (na.div_ceil(edge) as i32, nb.div_ceil(edge) as i32)
    }

    /// Whether a key addresses a tile intersecting this lattice. For a fine request the whole lattice
    /// can have more rays than fit in a u32, so check the tile's first ray without counting them all.
    #[must_use]
    pub fn contains_tile(&self, id: &TileId) -> bool {
        let edge = f64::from(tile_edge(id.level));
        let pitch = self.pitch_at(id.level);
        let contains = |index: i32, axis: Axis| {
            index >= 0 && f64::from(index) * edge <= self.extent_along(axis) / pitch + INDEX_EPS
        };
        let (a, b) = id.axis.plane_axes();
        contains(id.u, a) && contains(id.v, b) && (0..self.layers(id.axis)).contains(&id.w)
    }

    /// Perpendicular `PartFrame` coordinates of ray `(a, b)` of set `axis` at `level`.
    #[must_use]
    pub fn ray_position(&self, axis: Axis, level: i8, a: u32, b: u32) -> (f64, f64) {
        let (pa, pb) = axis.plane_axes();
        let p = self.pitch_at(level);
        (pa.coord(self.origin) + f64::from(a) * p, pb.coord(self.origin) + f64::from(b) * p)
    }

    /// Lattice-origin coordinate along `axis` (`ray_origin_mm`).
    #[must_use]
    pub fn origin_along(&self, axis: Axis) -> f64 {
        axis.coord(self.origin)
    }

    /// Inclusive ray index ranges whose lattice positions lie within `[lo, hi]` on the plane axes (`PartFrame`
    /// coordinates), clamped to the lattice; `None` when no ray lies inside. Rays exactly on the boundary are
    /// included (conservative).
    #[must_use]
    pub fn rays_in_rect(&self, axis: Axis, level: i8, lo: (f64, f64), hi: (f64, f64)) -> Option<RayRect> {
        let (pa, pb) = axis.plane_axes();
        let p = self.pitch_at(level);
        let (na, nb) = self.ray_counts(axis, level);
        let range = |lo: f64, hi: f64, origin: f64, n: u32| -> Option<(u32, u32)> {
            let first = ((lo - origin) / p - INDEX_EPS).ceil().max(0.0);
            let last = ((hi - origin) / p + INDEX_EPS).floor().min(f64::from(n) - 1.0);
            (first.is_finite() && last.is_finite() && first <= last).then_some((first as u32, last as u32))
        };
        let (a0, a1) = range(lo.0, hi.0, pa.coord(self.origin), na)?;
        let (b0, b1) = range(lo.1, hi.1, pb.coord(self.origin), nb)?;
        Some(RayRect { a0, a1, b0, b1 })
    }

    /// The tile holding ray `(a, b)` in layer `w`, and the ray's index inside it (`b' * edge + a'`).
    #[must_use]
    pub fn tile_of_ray(&self, axis: Axis, level: i8, a: u32, b: u32, w: i32) -> (TileId, usize) {
        let edge = u32::from(tile_edge(level));
        let id = TileId { axis, level, u: (a / edge) as i32, v: (b / edge) as i32, w };
        (id, ((b % edge) * edge + (a % edge)) as usize)
    }

    /// Ray indices `(a, b)` of in-tile ray `index` of `tile`.
    #[must_use]
    pub fn ray_of_tile(tile: &TileId, index: usize) -> (u32, u32) {
        let edge = usize::from(tile_edge(tile.level));
        let a = tile.u as usize * edge + index % edge;
        let b = tile.v as usize * edge + index / edge;
        (a as u32, b as u32)
    }

    /// Whether ray `(a, b)` of set `axis` exists at `level`.
    #[must_use]
    pub fn ray_present(&self, axis: Axis, level: i8, a: u32, b: u32) -> bool {
        let (na, nb) = self.ray_counts(axis, level);
        a < na && b < nb
    }

    /// The cell holding `PartFrame` point `point`.
    #[must_use]
    pub fn cell_of_point(&self, point: DVec3) -> CellId {
        let c = (point - self.origin) / self.cell_side();
        CellId { x: c.x.floor() as i32, y: c.y.floor() as i32, z: c.z.floor() as i32 }
    }

    /// Every tile id of the set `axis` at `level`, sorted.
    #[must_use]
    pub fn all_tiles(&self, axis: Axis, level: i8) -> Vec<TileId> {
        let (tu, tv) = self.tile_counts(axis, level);
        let mut out = Vec::with_capacity((tu * tv * self.layers(axis)) as usize);
        for u in 0..tu {
            for v in 0..tv {
                for w in 0..self.layers(axis) {
                    out.push(TileId { axis, level, u, v, w });
                }
            }
        }
        out
    }
}
