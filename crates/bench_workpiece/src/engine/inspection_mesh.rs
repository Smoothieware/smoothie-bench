//! Starting-stock surfaces and baseline/current classification for inspection (plan improve-6 section 3).
//!
//! The baseline mesh is contoured from rays the oracle evaluates at the newest retained `Reset`, on a
//! temporary lattice view at a coarse level, with the same extraction as live tiles. It never touches the
//! live tiles, so a pocket cut after the reset cannot leak into the starting stock.
use super::inspection::{material_at, Cutoff, InspectError};
use super::oracle::{ray_cell, PreparedSweeps};
use super::ray_edit::LayerRay;
use super::TriDexelWorkpiece;
use crate::lattice::LatticeDims;
use crate::resolution::geometry::COARSEST_LEVEL;
use crate::shm::contour::contour_surface;
use crate::shm::surface::SurfaceMesh;
use crate::tile::{TileHull, TileView};
use crate::types::{tile_edge, Axis, Interval, IntervalBuf, TileId};
use glam::DVec3;

/// Longest side of the first baseline lattice tried, in rays.
pub const BASELINE_MAX_SIDE: u32 = 384;
/// Raw baseline geometry limit: 25 bytes per vertex plus 4 per index plus header room.
pub const MAX_BASELINE_BYTES: usize = 4 * 1024 * 1024;
/// Room kept for the binary header and metadata inside the geometry limit.
const HEADER_ROOM: usize = 64 * 1024 + 16;

/// A contoured starting stock.
#[derive(Debug)]
pub struct BaselineMesh {
    /// The surface; positions are relative to `mesh.origin`, in the lattice frame.
    pub mesh: SurfaceMesh,
    /// Level of the temporary lattice actually used.
    pub level: i8,
    /// Ray spacing of that level, mm.
    pub spacing_mm: f64,
    /// The reset this shape belongs to.
    pub cutoff: Cutoff,
}

impl BaselineMesh {
    /// Raw array bytes of this mesh: `25 * vertices + 4 * indices`.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.mesh.positions.len() * 25 + self.mesh.indices.len() * 4
    }
}

/// Rays of one layer of one set, sampled for inspection only.
struct SampledTile {
    id: TileId,
    rays: Vec<Option<IntervalBuf>>,
    hull: TileHull,
}

impl TileView for SampledTile {
    fn id(&self) -> TileId {
        self.id
    }
    fn version(&self) -> u64 {
        0
    }
    fn ray(&self, index: usize) -> Option<&[Interval]> {
        self.rays.get(index).and_then(|ray| ray.as_deref())
    }
    fn hull(&self) -> TileHull {
        self.hull
    }
}

/// The first level whose lattice keeps every side at or below `max_side` rays.
#[must_use]
pub fn baseline_level(dims: &LatticeDims, max_side: u32) -> i8 {
    (0..=COARSEST_LEVEL)
        .find(|&level| Axis::ALL.iter().all(|&axis| dims.rays_along(axis, level) <= max_side))
        .unwrap_or(COARSEST_LEVEL)
}

impl TriDexelWorkpiece {
    /// The starting stock as a closed surface within `MAX_BASELINE_BYTES`, coarsening one level at a time.
    ///
    /// # Errors
    /// Missing history, cancellation, or geometry over the limit even at the coarsest level.
    pub fn baseline_mesh(&self, cancelled: &dyn Fn() -> bool) -> Result<BaselineMesh, InspectError> {
        let cutoff = self.inspection_cutoff()?;
        let dims = *self.dims();
        for level in baseline_level(&dims, BASELINE_MAX_SIDE)..=COARSEST_LEVEL {
            let tiles = self.sampled_tiles(&dims, level, cutoff.reset_op, cancelled)?;
            let views: Vec<&dyn TileView> = tiles.iter().map(|tile| tile as &dyn TileView).collect();
            let mut mesh = contour_surface(&views, &dims, level, self.journal.epoch());
            mesh.version = self.version();
            let result = BaselineMesh { mesh, level, spacing_mm: dims.pitch_at(level), cutoff };
            if result.payload_bytes() + HEADER_ROOM <= MAX_BASELINE_BYTES {
                return Ok(result);
            }
        }
        Err(InspectError::Budget("the starting stock exceeds 4 MiB even at the coarsest level".into()))
    }

    /// Materials at lattice-frame `points`: `[starting stock, current]` per point, both from the oracle at the
    /// given cutoff pair (the identical pair the caller displays).
    ///
    /// # Errors
    /// Missing history or cancellation.
    pub fn classify_points(
        &self,
        points: &[DVec3],
        cutoff: Cutoff,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<[u8; 2]>, InspectError> {
        let dims = *self.dims();
        let mut sweeps = PreparedSweeps::new();
        let mut out = Vec::new();
        out.try_reserve_exact(points.len()).map_err(|_| InspectError::Budget("classification".into()))?;
        for (index, point) in points.iter().enumerate() {
            if index.is_multiple_of(64) && cancelled() {
                return Err(InspectError::Cancelled);
            }
            if !point.is_finite() {
                return Err(
                    crate::error::WorkpieceError::BoundsTooLarge("point must be finite".into()).into()
                );
            }
            let along = point.z - dims.origin.z;
            if along < 0.0 || along >= dims.extent.z {
                out.push([0, 0]);
                continue;
            }
            let layer = dims.layer_of(Axis::Z, along);
            let lateral = (point.x, point.y);
            let mut sample = |op: u64| -> Result<u8, InspectError> {
                let ray =
                    self.evaluate_ray_at_position_with_sweeps(Axis::Z, lateral, layer, op, &mut sweeps)?;
                Ok(material_at(&ray, along as f32))
            };
            out.push([sample(cutoff.reset_op)?, sample(cutoff.cutoff_op)?]);
        }
        Ok(out)
    }

    fn sampled_tiles(
        &self,
        dims: &LatticeDims,
        level: i8,
        reset_op: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<SampledTile>, InspectError> {
        let mut sweeps = PreparedSweeps::new();
        let edge = usize::from(tile_edge(level));
        let mut tiles = Vec::new();
        for axis in Axis::ALL {
            let (tiles_u, tiles_v) = dims.tile_counts(axis, level);
            for w in 0..dims.layers(axis) {
                for v in 0..tiles_v {
                    if cancelled() {
                        return Err(InspectError::Cancelled);
                    }
                    for u in 0..tiles_u {
                        let id = TileId { axis, level, u, v, w };
                        let mut rays = Vec::with_capacity(edge * edge);
                        let mut hull = TileHull::EMPTY;
                        for index in 0..edge * edge {
                            let (a, b) = LatticeDims::ray_of_tile(&id, index);
                            if !dims.ray_present(axis, level, a, b) {
                                rays.push(None);
                                continue;
                            }
                            let ray = LayerRay::new(dims, axis, level, a, b, w);
                            let cell = ray_cell(axis, level, a, b, w);
                            let buf = self.evaluate_layer_ray(&ray, cell, reset_op, &mut sweeps)?;
                            if let (Some(first), Some(last)) = (buf.first(), buf.last()) {
                                hull = TileHull { min: hull.min.min(first.lo), max: hull.max.max(last.hi) };
                            }
                            rays.push(Some(buf));
                        }
                        tiles.push(SampledTile { id, rays, hull });
                    }
                }
            }
        }
        Ok(tiles)
    }
}
