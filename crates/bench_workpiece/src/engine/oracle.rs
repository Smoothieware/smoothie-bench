//! The ray oracle (spec 12 12.4, plan 12 AR-06): one ray at any level evaluated from the op log alone, with
//! the same per-ray functions the tile passes use, so it agrees with the tiles ray for ray. It replays the last
//! `Reset` at or before the requested op and then only the ops the cell index lists for the ray's cell; sweep
//! items whose box misses the ray laterally are skipped.
use super::ray_edit::{box_ray, initial_ray, stamp_ray, sweep_action, LayerRay};
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::ops::EditOp;
use crate::resolution::geometry::edge_rays;
use crate::stamp::{PreparedBody, Ranges};
use crate::sweep::{plan_substeps, sweep_items};
use crate::types::{Aabb, Axis, CellId, IntervalBuf};
use std::collections::BTreeMap;

pub(super) type PreparedSweeps = BTreeMap<u64, Vec<(PreparedBody, Aabb)>>;

impl TriDexelWorkpiece {
    /// The ray oracle at level 0: ray `(a, b)` of set `axis` in layer `w`, evaluated from the op log up to and
    /// including op `up_to_op`, independent of the stored tiles.
    #[must_use]
    pub fn evaluate_ray(&self, axis: Axis, a: u32, b: u32, w: i32, up_to_op: usize) -> IntervalBuf {
        self.evaluate_ray_at(axis, 0, a, b, w, up_to_op as u64).unwrap_or_default()
    }

    /// The ray oracle at `level` (`RES_LOG_TRUNCATED` when the ops it needs were dropped).
    pub fn evaluate_ray_at(
        &self,
        axis: Axis,
        level: i8,
        a: u32,
        b: u32,
        w: i32,
        up_to_op: u64,
    ) -> Result<IntervalBuf, WorkpieceError> {
        self.evaluate_layer_ray(
            &LayerRay::new(&self.dims, axis, level, a, b, w),
            ray_cell(axis, level, a, b, w),
            up_to_op,
            &mut PreparedSweeps::new(),
        )
    }

    /// Evaluate one axis-parallel ray at an arbitrary part-frame lateral position, without rounding it to a
    /// tile grid. Intervals are measured from the lattice origin along the ray axis.
    pub fn evaluate_ray_at_position(
        &self,
        axis: Axis,
        lateral: (f64, f64),
        w: i32,
        up_to_op: u64,
    ) -> Result<IntervalBuf, WorkpieceError> {
        self.evaluate_ray_at_position_with_sweeps(axis, lateral, w, up_to_op, &mut PreparedSweeps::new())
    }

    pub(super) fn evaluate_ray_at_position_with_sweeps(
        &self,
        axis: Axis,
        lateral: (f64, f64),
        w: i32,
        up_to_op: u64,
        sweeps: &mut PreparedSweeps,
    ) -> Result<IntervalBuf, WorkpieceError> {
        let (pa, pb) = axis.plane_axes();
        let (a, b) = (lateral.0 - self.dims.origin_along(pa), lateral.1 - self.dims.origin_along(pb));
        if !(0..self.dims.layers(axis)).contains(&w)
            || !(0.0..=self.dims.extent_along(pa)).contains(&a)
            || !(0.0..=self.dims.extent_along(pb)).contains(&b)
        {
            return Ok(IntervalBuf::new());
        }
        if !self.has_oracle_history {
            return Err(WorkpieceError::LogTruncated("stock has no reconstructible edit history".into()));
        }
        let side = self.dims.cell_side();
        let cell = cell_for_ray(axis, (a / side).floor() as i32, (b / side).floor() as i32, w);
        let ray = LayerRay::at_position(&self.dims, axis, lateral, (a, b), w);
        self.evaluate_layer_ray(&ray, cell, up_to_op, sweeps)
    }

    pub(super) fn evaluate_layer_ray(
        &self,
        ray: &LayerRay,
        cell: CellId,
        up_to_op: u64,
        sweeps: &mut PreparedSweeps,
    ) -> Result<IntervalBuf, WorkpieceError> {
        let last = up_to_op.min((self.ops.len() as u64).saturating_sub(1));
        let start = self.ops.last_reset_at_or_before(last);
        if self.ops.truncated_before().is_some_and(|t| start < t) {
            return Err(WorkpieceError::LogTruncated(format!("op {start} was dropped from the op log")));
        }
        let mut buf = IntervalBuf::new();
        if let Some(EditOp::Reset { shape }) = self.ops.op(start).as_deref() {
            initial_ray(&self.dims, shape, ray, &mut buf);
        }
        // The cell index lists the ops since the newest reset; for an older point in time, scan the log.
        let newest_reset = self.ops.last_reset_at_or_before(u64::MAX);
        let ops: Vec<u64> = if start == newest_reset {
            self.index.ops(cell, Some(start), last)
        } else {
            (start + 1..=last).collect()
        };
        let mut ranges = Ranges::new();
        let (plane_a, plane_b) = ray.axis.plane_axes();
        let (a, b) = ray.lateral;
        let pad = self.dims.pitch * 1e-3;
        for index in ops {
            let Some(logged) = self.ops.get(index) else {
                return Err(WorkpieceError::LogTruncated(format!("op {index} was dropped from the op log")));
            };
            // A sweep's recorded box is the union of the same item boxes used by oracle_step.
            // This avoids looking up prepared stamps for every ray in a cell crossed by a long job.
            if matches!(logged.op.as_ref(), EditOp::Subtract { .. } | EditOp::Add { .. })
                && logged.bbox.is_some_and(|bounds| {
                    a < plane_a.coord(bounds.min) - pad
                        || a > plane_a.coord(bounds.max) + pad
                        || b < plane_b.coord(bounds.min) - pad
                        || b > plane_b.coord(bounds.max) + pad
                })
            {
                continue;
            }
            oracle_step(&self.dims, &logged.op, ray, &mut ranges, &mut buf, index, sweeps);
        }
        Ok(buf)
    }
}

pub(super) fn oracle_step(
    dims: &LatticeDims,
    op: &EditOp,
    ray: &LayerRay,
    ranges: &mut Ranges,
    buf: &mut IntervalBuf,
    index: u64,
    sweeps: &mut PreparedSweeps,
) {
    match op {
        EditOp::Reset { shape } => initial_ray(dims, shape, ray, buf),
        EditOp::SubtractBox { min, max } => {
            box_ray(dims, ray, *min, *max, None, buf);
        }
        EditOp::SubtractBoxes { boxes } => {
            for bbox in boxes {
                box_ray(dims, ray, bbox.min, bbox.max, None, buf);
            }
        }
        EditOp::AddBox { min, max, material, tag } => {
            box_ray(dims, ray, *min, *max, Some((material.0, tag.0)), buf);
        }
        EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
            let Some(action) = sweep_action(op) else { return };
            let items = sweeps.entry(index).or_insert_with(|| {
                let cutting_only = matches!(op, EditOp::Subtract { .. });
                let path = &sweep.path;
                let Ok(plan) = plan_substeps(
                    &path.start,
                    &path.end,
                    path.max_substep_mm,
                    dims.pitch,
                    sweep.body.bounding_radius(),
                ) else {
                    return Vec::new();
                };
                sweep_items(&sweep.body, &path.start, &path.end, &plan, cutting_only)
            });
            let (pa, pb) = ray.axis.plane_axes();
            let pad = dims.pitch * 1e-3;
            for (prepared, bbox) in items {
                let (la, lb) = ray.lateral;
                let misses = la < pa.coord(bbox.min) - pad
                    || la > pa.coord(bbox.max) + pad
                    || lb < pb.coord(bbox.min) - pad
                    || lb > pb.coord(bbox.max) + pad;
                if !misses {
                    stamp_ray(prepared, ray, action, ranges, buf);
                }
            }
        }
        EditOp::Refixture { .. } | EditOp::LayerOp { .. } | EditOp::DeleteConnectedBody { .. } => {}
    }
}

/// The cell of ray `(a, b)` of set `axis` at `level` in layer `w`.
#[must_use]
pub fn ray_cell(axis: Axis, level: i8, a: u32, b: u32, w: i32) -> CellId {
    let rays = edge_rays(level);
    cell_for_ray(axis, (a / rays) as i32, (b / rays) as i32, w)
}

fn cell_for_ray(axis: Axis, ca: i32, cb: i32, w: i32) -> CellId {
    match axis {
        Axis::Z => CellId { x: ca, y: cb, z: w },
        Axis::X => CellId { x: w, y: ca, z: cb },
        Axis::Y => CellId { x: ca, y: w, z: cb },
    }
}
