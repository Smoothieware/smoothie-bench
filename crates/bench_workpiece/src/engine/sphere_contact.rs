//! Sphere contact against the edit history, independent of stored tile levels.
use super::{oracle::PreparedSweeps, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::ops::EditOp;
use crate::sweep::{plan_substeps, sweep_items};
use crate::types::{Aabb, Axis, MaterialId, MIN_INTERVAL_MM};
use glam::DVec3;

/// Nearest workpiece point found within a probe's spherical tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereContact {
    /// Contact point in part coordinates.
    pub point_mm: DVec3,
    /// Distance from the probe centre to the contact point.
    pub distance_mm: f64,
    /// Material touched by the tip.
    pub material: MaterialId,
}

/// Cap the work of a single synchronous contact query.
const MAX_RAYS: u64 = 100_000;

impl TriDexelWorkpiece {
    /// Samples axis-parallel rays across a sphere's footprint at the requested lateral spacing.
    /// Each sampled ray is evaluated from the edit history, including rays between the stored grid points.
    /// The result describes the closest sampled contact. The spacing controls lateral sampling error.
    #[allow(clippy::float_cmp)] // Exact ties only: the first of equally distant contacts is kept.
    pub fn sphere_contact(
        &self,
        centre: DVec3,
        radius_mm: f64,
        spacing_mm: f64,
        accepts_material: impl Fn(MaterialId) -> bool,
    ) -> Result<Option<SphereContact>, WorkpieceError> {
        if !centre.is_finite()
            || !radius_mm.is_finite()
            || radius_mm < 0.0
            || !spacing_mm.is_finite()
            || spacing_mm <= 0.0
            || radius_mm / spacing_mm > f64::from(i32::MAX / 2)
        {
            return Err(WorkpieceError::ProbeQueryInvalid("invalid sphere or sample spacing".into()));
        }
        if self.removed_ball(centre, radius_mm) {
            return Ok(None);
        }
        let dims = self.dims();
        let last = (self.op_log().len() as u64).saturating_sub(1);
        let mut closest = None;
        let mut best_squared = radius_mm * radius_mm;
        let mut rays = 0;
        let mut sweeps = PreparedSweeps::new();
        for axis in Axis::ALL {
            let (pa, pb) = axis.plane_axes();
            let offsets = |plane: Axis| {
                let origin = dims.origin_along(plane);
                let relative = plane.coord(centre) - origin;
                let low = (-radius_mm).max(-relative);
                let high = radius_mm.min(dims.extent_along(plane) - relative);
                let first = (low / spacing_mm).ceil();
                let last = (high / spacing_mm).floor();
                (first as i32)..=(last as i32)
            };
            let a = offsets(pa);
            let b = offsets(pb);
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let along = axis.coord(centre);
            let origin = dims.origin_along(axis);
            if along + radius_mm < origin || along - radius_mm > origin + dims.extent_along(axis) {
                continue;
            }
            let first_layer = dims.layer_of(axis, along - origin - radius_mm);
            let last_layer = dims.layer_of(axis, along - origin + radius_mm);
            let count = |range: &std::ops::RangeInclusive<i32>| {
                (i64::from(*range.end()) - i64::from(*range.start()) + 1) as u64
            };
            rays += count(&a)
                .saturating_mul(count(&b))
                .saturating_mul((last_layer - first_layer + 1) as u64)
                .min(MAX_RAYS + 1);
            if rays > MAX_RAYS {
                return Err(WorkpieceError::ProbeQueryInvalid(format!(
                    "probe footprint exceeds {MAX_RAYS} sampled rays"
                )));
            }
            for j in b {
                let db = f64::from(j) * spacing_mm;
                for i in a.clone() {
                    let da = f64::from(i) * spacing_mm;
                    let lateral_squared = da.mul_add(da, db * db);
                    if lateral_squared > best_squared {
                        continue;
                    }
                    let lateral = (pa.coord(centre) + da, pb.coord(centre) + db);
                    for layer in first_layer..=last_layer {
                        let intervals = self.evaluate_ray_at_position_with_sweeps(
                            axis,
                            lateral,
                            layer,
                            last,
                            &mut sweeps,
                        )?;
                        for interval in intervals {
                            let material = MaterialId(interval.material);
                            if !accepts_material(material) {
                                continue;
                            }
                            let contact_along =
                                along.clamp(origin + f64::from(interval.lo), origin + f64::from(interval.hi));
                            let delta = contact_along - along;
                            let distance_squared = delta.mul_add(delta, lateral_squared);
                            if distance_squared > best_squared
                                || (closest.is_some() && distance_squared == best_squared)
                            {
                                continue;
                            }
                            best_squared = distance_squared;
                            closest = Some(SphereContact {
                                point_mm: centre + pa.unit() * da + pb.unit() * db + axis.unit() * delta,
                                distance_mm: best_squared.sqrt(),
                                material,
                            });
                            if best_squared == 0.0 {
                                return Ok(closest);
                            }
                        }
                    }
                }
            }
        }
        Ok(closest)
    }

    // A later deposition may refill a cavity. Scan backward until a possible refill or a single cut
    // proves that the entire query is clear. Keep a margin for the lattice oracle's round-off.
    fn removed_ball(&self, centre: DVec3, radius: f64) -> bool {
        if !self.has_oracle_history() {
            return false;
        }
        let dims = self.dims();
        let margin = (dims.pitch / 2048.0).max(f64::from(MIN_INTERVAL_MM))
            + dims.extent.max_element() * 2.0 * f64::from(f32::EPSILON);
        let radius = radius + margin;
        let padding = DVec3::splat(radius);
        let ball = Aabb { min: centre - padding, max: centre + padding };
        let contains = |bounds: Aabb| ball.min.cmpgt(bounds.min).all() && ball.max.cmplt(bounds.max).all();
        let last = (self.op_log().len() as u64).saturating_sub(1);
        let reset = self.ops.last_reset_at_or_before(last);
        if self.ops.truncated_before().is_some_and(|before| reset < before) {
            return false;
        }
        for index in (reset + 1..=last).rev() {
            let Some(logged) = self.ops.get(index) else { return false };
            if logged.bbox.is_some_and(|bounds| !bounds.intersects(&ball)) {
                continue;
            }
            match logged.op.as_ref() {
                EditOp::Add { .. } | EditOp::AddBox { .. } => return false,
                EditOp::SubtractBox { min, max } if contains(Aabb { min: *min, max: *max }) => {
                    return true;
                }
                EditOp::SubtractBoxes { boxes } if boxes.iter().copied().any(contains) => return true,
                EditOp::Subtract { sweep } => {
                    let path = &sweep.path;
                    let Ok(plan) = plan_substeps(
                        &path.start,
                        &path.end,
                        path.max_substep_mm,
                        dims.pitch,
                        sweep.body.bounding_radius(),
                    ) else {
                        return false;
                    };
                    let items = sweep_items(&sweep.body, &path.start, &path.end, &plan, true);
                    if items
                        .iter()
                        .any(|(body, bounds)| contains(*bounds) && body.contains_ball(centre, radius))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::ChangeSource;
    use crate::ops::{InitialShape, StampSweep, SweepPath, WorkpieceConfig};
    use crate::stamp::StampBody;
    use crate::sweep::Pose;
    use crate::tool_profile::ToolProfile;
    use crate::types::TagId;
    use bench_types::SimTime;

    #[test]
    fn a_milled_ball_is_clear_until_later_deposition() {
        let material = MaterialId(1);
        let cfg = WorkpieceConfig::new(
            "probe-cut",
            DVec3::ZERO,
            DVec3::splat(4.0),
            0.1,
            InitialShape::Block { material },
        );
        let mut stock = TriDexelWorkpiece::create(cfg, 1).unwrap();
        let path = SweepPath {
            start: Pose::new(DVec3::new(1.0, 2.0, 1.0), DVec3::Z),
            end: Pose::new(DVec3::new(3.0, 2.0, 1.0), DVec3::Z),
            max_substep_mm: 0.025,
        };
        let cut = EditOp::Subtract {
            sweep: StampSweep {
                body: StampBody::revolved(ToolProfile::flat(2.0, 2.5, 0.0, 2.5)),
                path,
                tag: TagId(0),
            },
        };
        stock.apply(&cut, SimTime(1), &ChangeSource::User).unwrap();

        let centre = DVec3::splat(2.0);
        assert!(stock.removed_ball(centre, 0.2));
        assert!(stock.sphere_contact(centre, 0.2, 0.01, |_| true).unwrap().is_none());
        let floor = DVec3::new(2.0, 2.0, 1.199);
        assert!(!stock.removed_ball(floor, 0.2));
        assert!(stock.sphere_contact(floor, 0.2, 0.01, |_| true).unwrap().is_some());
        let refill = EditOp::AddBox {
            min: centre - DVec3::splat(0.1),
            max: centre + DVec3::splat(0.1),
            material,
            tag: TagId(0),
        };
        stock.apply(&refill, SimTime(2), &ChangeSource::User).unwrap();
        assert!(!stock.removed_ball(centre, 0.2));
        assert!(stock.sphere_contact(centre, 0.2, 0.01, |_| true).unwrap().is_some());
    }
}
