//! Queries on the stored tiles (spec 04 4.11, plan 04 WP-20 and WP-21): point inside, height, volume, bounding
//! box and a Z-ray cast. All run over sorted tiles and integer accumulators, so answers are deterministic.
use crate::engine::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::ops::StampSweep;
use crate::stamp::PreparedBody;
use crate::sweep::{all_poses, plan_substeps};
use crate::tile::TileView;
use crate::types::{Aabb, Axis, Interval, TileId};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod body_count;
mod collision;
mod raycast;
pub use body_count::Body;
pub use collision::{CollisionRequest, CollisionResult};
pub use raycast::RayHit;

/// Total volume by material, mm^3 (Z set only).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VolumeReport {
    /// Total, mm^3.
    pub total_mm3: f64,
    /// By material id.
    pub by_material: BTreeMap<u8, f64>,
}

/// Height sampled from the four surrounding Z rays.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceHeight {
    /// Surface height in the part frame, in millimetres.
    pub z_mm: f64,
    /// A neighbouring ray was empty, so this is the nearest available sample.
    pub partial: bool,
}

/// Material samples of an axis-aligned cross-section, in ray-set order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceBitmap {
    /// Number of samples along the first perpendicular axis.
    pub width: u32,
    /// Number of samples along the second perpendicular axis.
    pub height: u32,
    /// Row-major material IDs, with zero for air.
    pub material_ids: Vec<u8>,
}

impl TriDexelWorkpiece {
    /// Sample the plane normal to `axis` at the part-frame coordinate `position_mm`.
    /// Downsampling keeps one of every two lattice rays along each perpendicular axis.
    /// With `exact`, reconstruct level-0 samples inside coarse cells through the op log.
    ///
    /// # Errors
    /// The coordinate is non-finite, the bitmap exceeds the memory limit, or exact reconstruction fails.
    pub fn slice(
        &self,
        axis: Axis,
        position_mm: f64,
        downsample: bool,
        exact: bool,
    ) -> Result<SliceBitmap, WorkpieceError> {
        if !position_mm.is_finite() {
            return Err(WorkpieceError::BoundsTooLarge("slice coordinate must be finite".into()));
        }
        let dims = self.dims();
        let (columns, rows) = dims.ray_counts(axis, 0);
        let stride = if downsample { 2 } else { 1 };
        let width = columns.div_ceil(stride);
        let height = rows.div_ceil(stride);
        let bytes = u64::from(width) * u64::from(height);
        if bytes > self.config().max_memory_bytes {
            return Err(WorkpieceError::MemoryLimit(bytes));
        }
        let size = usize::try_from(bytes).map_err(|_| WorkpieceError::MemoryLimit(bytes))?;
        let mut material_ids = Vec::new();
        material_ids.try_reserve_exact(size).map_err(|_| WorkpieceError::MemoryLimit(bytes))?;
        let position = position_mm - dims.origin_along(axis);
        let last_layer = dims.layers(axis) - 1;
        if position < 0.0 || position >= dims.layer_bounds(last_layer).1 {
            material_ids.resize(size, 0);
        } else {
            let layer = dims.layer_of(axis, position);
            for row in 0..height {
                for col in 0..width {
                    let (a, b) = (col * stride, row * stride);
                    let level = self.level_of(crate::engine::ray_cell(axis, 0, a, b, layer));
                    let material_at = |ray: &[Interval]| {
                        let position = position as f32;
                        let index = ray.partition_point(|iv| iv.hi <= position);
                        ray.get(index).filter(|iv| iv.contains(position)).map_or(0, |iv| iv.material)
                    };
                    let material = if exact && level > 0 {
                        material_at(&self.evaluate_ray_at(axis, 0, a, b, layer, u64::MAX)?)
                    } else {
                        let shift = u32::try_from(level).unwrap_or(0);
                        let (id, index) = dims.tile_of_ray(axis, level, a >> shift, b >> shift, layer);
                        self.tile(&id).and_then(|tile| tile.ray(index)).map_or(0, material_at)
                    };
                    material_ids.push(material);
                }
            }
        }
        Ok(SliceBitmap { width, height, material_ids })
    }

    /// The intervals of the level-0 Z ray `(a, b)` over every layer, absolute along the ray from the lattice
    /// origin. In a coarser cell the ray at or below it on that cell's lattice stands in (`(a >> k, b >> k)`,
    /// which stays in the same cell because cells are aligned to 256 level-0 rays).
    #[must_use]
    pub fn z_ray(&self, a: u32, b: u32) -> Vec<Interval> {
        let mut out = Vec::new();
        let cell_edge = u32::from(crate::types::CELL_RAYS_AT_LEVEL_0);
        for w in 0..self.dims().layers(Axis::Z) {
            let cell = crate::types::CellId { x: (a / cell_edge) as i32, y: (b / cell_edge) as i32, z: w };
            let level = self.level_of(cell);
            let k = u32::try_from(level).unwrap_or(0);
            let (id, index) = self.dims().tile_of_ray(Axis::Z, level, a >> k, b >> k, w);
            if let Some(ray) = self.tile(&id).and_then(|t| t.ray(index)) {
                out.extend_from_slice(ray);
            }
        }
        out
    }

    /// The material containing `point` (half-open rule on the nearest Z ray), or `None`.
    #[must_use]
    pub fn point_inside(&self, point: DVec3) -> Option<u8> {
        if !point.is_finite() {
            return None;
        }
        let dims = self.dims();
        let rel = point - dims.origin;
        let (a, b) = ((rel.x / dims.pitch).round(), (rel.y / dims.pitch).round());
        if a < 0.0 || b < 0.0 || !dims.ray_present(Axis::Z, 0, a as u32, b as u32) {
            return None;
        }
        let z = rel.z as f32;
        let ray = self.z_ray(a as u32, b as u32);
        let index = ray.partition_point(|iv| iv.hi <= z);
        ray.get(index).filter(|iv| iv.contains(z)).map(|iv| iv.material)
    }

    /// The absolute top Z of the material under `(x, y)` (nearest Z ray), or `None` when the ray is empty.
    #[must_use]
    pub fn height_at(&self, x: f64, y: f64) -> Option<f64> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let dims = self.dims();
        let (a, b) = (((x - dims.origin.x) / dims.pitch).round(), ((y - dims.origin.y) / dims.pitch).round());
        if a < 0.0 || b < 0.0 || !dims.ray_present(Axis::Z, 0, a as u32, b as u32) {
            return None;
        }
        self.z_ray(a as u32, b as u32).last().map(|iv| dims.origin.z + f64::from(iv.hi))
    }

    /// Interpolate the top surfaces at or below `above_z`, or the highest surfaces when it is absent.
    /// With missing neighbours, use the closest available ray and mark the answer partial.
    #[must_use]
    pub fn surface_height(&self, x: f64, y: f64, above_z: Option<f64>) -> Option<SurfaceHeight> {
        self.sample_surface(x, y, above_z, |a, b| Ok(self.z_ray(a, b))).ok().flatten()
    }

    /// Sample the surface through the level-0 oracle wherever tiles are stored at a coarser level.
    ///
    /// # Errors
    /// Returns a workpiece error if the exact ray cannot be reconstructed.
    pub fn surface_height_exact(
        &self,
        x: f64,
        y: f64,
        above_z: Option<f64>,
    ) -> Result<Option<SurfaceHeight>, WorkpieceError> {
        self.sample_surface(x, y, above_z, |a, b| self.z_ray_exact(a, b))
    }

    fn sample_surface(
        &self,
        x: f64,
        y: f64,
        above_z: Option<f64>,
        ray: impl Fn(u32, u32) -> Result<Vec<Interval>, WorkpieceError>,
    ) -> Result<Option<SurfaceHeight>, WorkpieceError> {
        let dims = self.dims();
        let a = (x - dims.origin.x) / dims.pitch;
        let b = (y - dims.origin.y) / dims.pitch;
        if !a.is_finite() || !b.is_finite() || above_z.is_some_and(|z| !z.is_finite()) {
            return Ok(None);
        }
        let (base_a, base_b) = (a.floor(), b.floor());
        let (fx, fy) = (a - base_a, b - base_b);
        let mut nearest = None;
        let mut best_distance = f64::INFINITY;
        let mut interpolated = 0.0;
        let mut partial = false;
        for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
            for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
                let (col, row) = (base_a + dx, base_b + dy);
                let top = if col >= 0.0 && row >= 0.0 && dims.ray_present(Axis::Z, 0, col as u32, row as u32)
                {
                    ray(col as u32, row as u32)?
                        .iter()
                        .rev()
                        .map(|iv| dims.origin.z + f64::from(iv.hi))
                        .find(|top| above_z.is_none_or(|limit| *top <= limit))
                } else {
                    None
                };
                if let Some(top) = top {
                    interpolated += top * wx * wy;
                    let distance = (fx - dx).powi(2) + (fy - dy).powi(2);
                    if distance < best_distance {
                        best_distance = distance;
                        nearest = Some(top);
                    }
                } else {
                    partial = true;
                }
            }
        }
        Ok(nearest.map(|top| SurfaceHeight { z_mm: if partial { top } else { interpolated }, partial }))
    }

    /// Volume of the material, from the Z set: every interval length times the square of its tile's level
    /// pitch, accumulated in integer micro-cubic-millimetres per ray.
    #[must_use]
    pub fn volume(&self) -> VolumeReport {
        self.volume_in(None, None)
    }

    /// Volume sampled by stored Z rays, optionally clipped to a part-frame region and one material.
    #[must_use]
    pub fn volume_in(&self, region: Option<Aabb>, material: Option<u8>) -> VolumeReport {
        let dims = self.dims();
        let mut by_material: BTreeMap<u8, i64> = BTreeMap::new();
        if region
            .is_some_and(|region| region.is_empty() || !region.min.is_finite() || !region.max.is_finite())
        {
            return VolumeReport::default();
        }
        for (id, tile) in self.tiles() {
            if id.axis != Axis::Z {
                continue;
            }
            let pitch = dims.pitch_at(id.level);
            let footprint = pitch * pitch;
            let count = usize::from(tile.edge()).pow(2);
            for index in 0..count {
                if let Some(region) = region {
                    let (a, b) = LatticeDims::ray_of_tile(id, index);
                    let (x, y) = dims.ray_position(Axis::Z, id.level, a, b);
                    if x < region.min.x || x >= region.max.x || y < region.min.y || y >= region.max.y {
                        continue;
                    }
                }
                for iv in tile.ray(index).unwrap_or(&[]) {
                    if material.is_some_and(|material| material != iv.material) {
                        continue;
                    }
                    let length = region.map_or_else(
                        || f64::from(iv.hi - iv.lo),
                        |region| {
                            let hi = f64::from(iv.hi).min(region.max.z - dims.origin.z);
                            let lo = f64::from(iv.lo).max(region.min.z - dims.origin.z);
                            (hi - lo).max(0.0)
                        },
                    );
                    if length == 0.0 {
                        continue;
                    }
                    let um3 = libm::round(length * footprint * 1e9) as i64;
                    *by_material.entry(iv.material).or_default() += um3;
                }
            }
        }
        let total: i64 = by_material.values().sum();
        VolumeReport {
            total_mm3: total as f64 * 1e-9,
            by_material: by_material.into_iter().map(|(m, v)| (m, v as f64 * 1e-9)).collect(),
        }
    }

    /// Bounding box of the material (from Z rays; lateral extent is the ray positions).
    #[must_use]
    pub fn bounding_box(&self) -> Option<Aabb> {
        let dims = self.dims();
        let mut bbox = Aabb::EMPTY;
        for (id, tile) in self.tiles() {
            if id.axis != Axis::Z {
                continue;
            }
            for index in 0..usize::from(tile.edge()).pow(2) {
                let Some(ray) = tile.ray(index) else { continue };
                let (Some(first), Some(last)) = (ray.first(), ray.last()) else { continue };
                let (a, b) = LatticeDims::ray_of_tile(id, index);
                let (x, y) = dims.ray_position(Axis::Z, id.level, a, b);
                let lo = DVec3::new(x, y, dims.origin.z + f64::from(first.lo));
                let hi = DVec3::new(x, y, dims.origin.z + f64::from(last.hi));
                bbox = bbox.union(Aabb { min: lo, max: hi });
            }
        }
        (!bbox.is_empty()).then_some(bbox)
    }

    /// Every stored tile of one set, sorted (for surfaces and exports).
    #[must_use]
    pub fn set_tiles(&self, axis: Axis) -> Vec<(TileId, &dyn TileView)> {
        self.tiles()
            .filter(|(id, _)| id.axis == axis)
            .map(|(id, t)| (*id, t.as_ref() as &dyn TileView))
            .collect()
    }

    /// Whether the body swept along `sweep` (its flutes only when `cutting_only`) overlaps material, from the Z
    /// set; read-only (collision checks of spec 05 5.4.2). Tiles whose hull misses a stamp are skipped, so a
    /// sweep through air costs a few hull tests per stamp.
    ///
    /// # Errors
    /// An invalid body or a sweep needing too many substeps.
    pub fn sweep_overlaps(&self, sweep: &StampSweep, cutting_only: bool) -> Result<bool, WorkpieceError> {
        sweep.body.validate()?;
        let dims = *self.dims();
        let path = &sweep.path;
        let plan = plan_substeps(
            &path.start,
            &path.end,
            path.max_substep_mm,
            dims.pitch,
            sweep.body.bounding_radius(),
        )?;
        let levels: Vec<i8> = self.cell_levels().levels_in_use().collect();
        let poses = all_poses(&path.start, &path.end, &plan);
        for pose in &poses {
            let bbox = sweep.body.world_aabb(pose, cutting_only);
            let prepare = || PreparedBody::new(&sweep.body, pose, cutting_only);
            if self.pose_overlap(prepare, bbox, &[Axis::Z], &levels).is_some() {
                return Ok(true);
            }
        }
        // A stored-tile miss is exact only in level-0 cells (AR-12): confirm coarse cells at level 0.
        if self.cell_levels().is_uniform() && self.cell_levels().default_level() == 0 {
            return Ok(false);
        }
        self.coarse_overlap(sweep, cutting_only, &poses)
    }
}
