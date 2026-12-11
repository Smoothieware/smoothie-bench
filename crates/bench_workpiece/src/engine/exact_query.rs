//! Exact point queries at level 0 whatever the cell levels (spec 12: safety and contact checks confirm exactly).
//! In a level-0 cell the stored ray is read; in a coarser cell the level-0 ray comes from the confirmation cache
//! (`confirm_cache.rs`), which is bit-identical to the ray oracle. Used by the extrusion process for support,
//! first-layer and dragging checks (spec 05 5.5).
use super::confirm_cache::{BlockKey, BLOCK_RAYS};
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::tile::TileView;
use crate::types::{Axis, CellId, Interval, CELL_RAYS_AT_LEVEL_0};

impl TriDexelWorkpiece {
    /// The level-0 Z ray `(a, b)` over every layer, offsets from the lattice origin, exact in coarse cells too.
    pub fn z_ray_exact(&self, a: u32, b: u32) -> Result<Vec<Interval>, WorkpieceError> {
        let cell_edge = u32::from(CELL_RAYS_AT_LEVEL_0);
        let mut out = Vec::new();
        for w in 0..self.dims().layers(Axis::Z) {
            #[allow(clippy::cast_possible_wrap)]
            let cell = CellId { x: (a / cell_edge) as i32, y: (b / cell_edge) as i32, z: w };
            if self.level_of(cell) == 0 {
                let (id, index) = self.dims().tile_of_ray(Axis::Z, 0, a, b, w);
                if let Some(ray) = self.tile(&id).and_then(|t| t.ray(index)) {
                    out.extend_from_slice(ray);
                }
            } else {
                let key = BlockKey { bx: a / BLOCK_RAYS, by: b / BLOCK_RAYS, w };
                let index = ((b % BLOCK_RAYS) * BLOCK_RAYS + a % BLOCK_RAYS) as usize;
                self.with_confirmed_block(key, |rays| {
                    if let Some(ray) = rays.get(index) {
                        out.extend_from_slice(ray);
                    }
                })?;
            }
        }
        Ok(out)
    }

    /// The level-0 Z ray nearest to the part-frame point `(x, y)`, or `None` outside the lattice.
    fn nearest_z_ray(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let dims = self.dims();
        let (a, b) = (((x - dims.origin.x) / dims.pitch).round(), ((y - dims.origin.y) / dims.pitch).round());
        if a < 0.0 || b < 0.0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (a, b) = (a as u32, b as u32);
        dims.ray_present(Axis::Z, 0, a, b).then_some((a, b))
    }

    /// The top (part frame Z) of the highest material interval under `(x, y)` whose bottom is below `z`, exact
    /// at level 0; `None` when there is no such material or the point is outside the lattice.
    pub fn surface_below(&self, x: f64, y: f64, z: f64) -> Result<Option<f64>, WorkpieceError> {
        let Some((col, row)) = self.nearest_z_ray(x, y) else { return Ok(None) };
        let origin = self.dims().origin.z;
        let ray = self.z_ray_exact(col, row)?;
        Ok(ray.iter().rev().find(|iv| origin + f64::from(iv.lo) < z).map(|iv| origin + f64::from(iv.hi)))
    }

    /// The exact top of the material under `(x, y)`, part frame Z, or `None` when the column is empty.
    pub fn height_at_exact(&self, x: f64, y: f64) -> Result<Option<f64>, WorkpieceError> {
        Ok(self.top_exact(x, y)?.map(|(top, _)| top))
    }

    /// The exact top of the material under `(x, y)` (part frame Z) and the material of the top interval.
    pub fn top_exact(&self, x: f64, y: f64) -> Result<Option<(f64, u8)>, WorkpieceError> {
        let Some((a, b)) = self.nearest_z_ray(x, y) else { return Ok(None) };
        let origin = self.dims().origin.z;
        Ok(self.z_ray_exact(a, b)?.last().map(|iv| (origin + f64::from(iv.hi), iv.material)))
    }

    /// The material containing `point` on the nearest level-0 Z ray, exact in coarse cells too.
    pub fn material_at_exact(&self, point: glam::DVec3) -> Result<Option<u8>, WorkpieceError> {
        let Some((a, b)) = self.nearest_z_ray(point.x, point.y) else { return Ok(None) };
        #[allow(clippy::cast_possible_truncation)]
        let z = (point.z - self.dims().origin.z) as f32;
        Ok(self.z_ray_exact(a, b)?.iter().find(|iv| iv.contains(z)).map(|iv| iv.material))
    }

    /// The bottom of the lattice, part frame Z.
    #[must_use]
    pub fn bottom_z(&self) -> f64 {
        self.dims().origin.z
    }
}
