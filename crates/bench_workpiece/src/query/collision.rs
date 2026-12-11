//! Bounded, read-only collision query over all three stored ray sets.
use crate::engine::ray_edit::LayerRay;
use crate::engine::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::ops::StampSweep;
use crate::stamp::{PreparedBody, Ranges};
use crate::sweep::{plan_substeps, pose_at};
use crate::tile::TileView;
use crate::types::{tile_edge, Aabb, Axis, TileId};
use glam::DVec3;

/// A bounded sweep collision request in the workpiece frame.
pub struct CollisionRequest {
    /// Body and sweep path.
    pub sweep: StampSweep,
    /// Check only the cutting profile of a revolved tool.
    pub cutting_only_flutes: bool,
    /// Check only the shank of a revolved tool.
    pub ignore_flutes: bool,
    /// Maximum poses to inspect, including the initial pose.
    pub max_stamps: u32,
}

/// What the collision query observed before finding metal or reaching its budget.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CollisionResult {
    /// Whether a sampled ray overlapped the body.
    pub hit: bool,
    /// Witness point on the first overlapping sampled ray.
    pub first_hit: Option<DVec3>,
    /// Material ID at the witness point.
    pub overlapping_material: Option<u8>,
    /// The stamp budget ran out before the sweep was fully checked.
    pub partial: bool,
    /// Number of poses inspected.
    pub stamps_checked: u32,
}

impl TriDexelWorkpiece {
    /// Check stored material for overlap in sweep order, stopping at the first hit or stamp budget.
    /// Touching at an interval endpoint does not count as overlap.
    ///
    /// # Errors
    /// An invalid body or path, or a path requiring more than the maximum supported substeps.
    pub fn tool_collision(&self, request: &CollisionRequest) -> Result<CollisionResult, WorkpieceError> {
        let sweep = &request.sweep;
        sweep.body.validate()?;
        let path = &sweep.path;
        let plan = plan_substeps(
            &path.start,
            &path.end,
            path.max_substep_mm,
            self.dims().pitch,
            sweep.body.bounding_radius(),
        )?;
        let total = plan.count + 1;
        let checked = total.min(request.max_stamps);
        let levels: Vec<i8> = self.cell_levels().levels_in_use().collect();
        for step in 0..checked {
            let pose = pose_at(&path.start, &path.end, &plan, step);
            let bounds = sweep.body.world_aabb(&pose, request.cutting_only_flutes);
            let prepare = || {
                PreparedBody::for_collision(
                    &sweep.body,
                    &pose,
                    request.cutting_only_flutes,
                    request.ignore_flutes,
                )
            };
            if let Some((point, material)) = self.pose_overlap(prepare, bounds, &Axis::ALL, &levels) {
                return Ok(CollisionResult {
                    hit: true,
                    first_hit: Some(point),
                    overlapping_material: Some(material),
                    partial: false,
                    stamps_checked: step + 1,
                });
            }
        }
        Ok(CollisionResult {
            partial: checked < total,
            stamps_checked: checked,
            ..CollisionResult::default()
        })
    }

    pub(super) fn pose_overlap(
        &self,
        prepare: impl Fn() -> PreparedBody,
        bounds: Aabb,
        axes: &[Axis],
        levels: &[i8],
    ) -> Option<(DVec3, u8)> {
        let dims = self.dims();
        let mut ranges = Ranges::new();
        let mut prepared = None;
        for &axis in axes {
            let (plane_a, plane_b) = axis.plane_axes();
            let origin = dims.origin_along(axis);
            let (lo, hi) = (axis.coord(bounds.min) - origin, axis.coord(bounds.max) - origin);
            if hi < 0.0 || lo > dims.layer_bounds(dims.layers(axis) - 1).1 {
                continue;
            }
            let first_layer = dims.layer_of(axis, lo);
            let last_layer = dims.layer_of(axis, hi);
            for &level in levels {
                let edge = u32::from(tile_edge(level));
                let Some(rect) = dims.rays_in_rect(
                    axis,
                    level,
                    (plane_a.coord(bounds.min), plane_b.coord(bounds.min)),
                    (plane_a.coord(bounds.max), plane_b.coord(bounds.max)),
                ) else {
                    continue;
                };
                for w in first_layer..=last_layer {
                    for u in rect.a0 / edge..=rect.a1 / edge {
                        for v in rect.b0 / edge..=rect.b1 / edge {
                            let id = TileId { axis, level, u: u as i32, v: v as i32, w };
                            let Some(tile) = self.tile(&id) else { continue };
                            if !tile.hull().meets(lo as f32, hi as f32) {
                                continue;
                            }
                            let (tile_a, tile_b) = (u * edge, v * edge);
                            for b in rect.b0.max(tile_b)..=rect.b1.min(tile_b + edge - 1) {
                                for a in rect.a0.max(tile_a)..=rect.a1.min(tile_a + edge - 1) {
                                    let index = ((b - tile_b) * edge + (a - tile_a)) as usize;
                                    let Some(ray) = tile.ray(index).filter(|ray| !ray.is_empty()) else {
                                        continue;
                                    };
                                    let layer = LayerRay::new(dims, axis, level, a, b, w);
                                    let reference = layer.ray_ref();
                                    let body = prepared.get_or_insert_with(&prepare);
                                    body.ray_ranges(&reference, layer.q, &mut ranges);
                                    for &(from, to) in &ranges {
                                        for iv in ray {
                                            let start = from.max(f64::from(iv.lo));
                                            let end = to.min(f64::from(iv.hi));
                                            if start < end {
                                                let point = reference.origin
                                                    + axis.unit() * f64::midpoint(start, end);
                                                return Some((point, iv.material));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }
}
