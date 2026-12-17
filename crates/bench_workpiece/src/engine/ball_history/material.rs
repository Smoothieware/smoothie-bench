//! Material queries of the [`History`]: which material, if any, a point or a small ball is sure to be in.
use super::{Edit, History, ACCEPTED, AIR, REJECTED};
use crate::ray_ops::AddPolicy;
use crate::types::MaterialId;
use glam::DVec3;

impl History {
    /// Check interior material, or a boundary with accepted material immediately adjacent.
    pub fn witness_material(
        &self,
        point: DVec3,
        slack: f64,
        toward_material: DVec3,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> Option<MaterialId> {
        // Every probe below lies within `step * sqrt(3)` of `point` (`toward_material` has length at most 1),
        // so a piece near one of them within `slack` is near `point` within `slack` plus that distance.
        let step = slack * 4.0;
        if !self.may_accept(point, slack, accepts) {
            return None;
        }
        let accepts = |id: &MaterialId| accepts(*id);
        self.interior(point, slack).filter(accepts).or_else(|| {
            // The probes that follow are many and nearly at the same place: scan the pieces once.
            let reach = slack + step * 1.75 + 1e-8;
            let subset = self.candidates(point, reach);
            std::iter::once(toward_material)
                .chain((-1..=1).flat_map(|x| {
                    (-1..=1).flat_map(move |y| {
                        (-1..=1).map(move |z| DVec3::new(f64::from(x), f64::from(y), f64::from(z)))
                    })
                }))
                .find_map(|direction| {
                    self.interior_in(Some(&subset), point + step * direction, slack).filter(accepts)
                })
        })
    }

    /// Classify all points of a ball with a conservative signed-distance interval around its centre.
    pub fn may_accept(
        &self,
        point: DVec3,
        half_diagonal: f64,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> bool {
        self.may_accept_in(None, point, half_diagonal, accepts)
    }

    fn may_accept_in(
        &self,
        subset: Option<&[u32]>,
        point: DVec3,
        half_diagonal: f64,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> bool {
        if self.lattice.project(point).0 > half_diagonal {
            return false;
        }
        let mut possible = AIR;
        for (piece, distance) in self.deciding_tail(subset, point, half_diagonal, half_diagonal) {
            if distance > half_diagonal {
                continue;
            }
            let in_shape = match piece.edit {
                Edit::Cut => AIR,
                Edit::Add(id, policy) => {
                    let fill = if accepts(id) { ACCEPTED } else { REJECTED };
                    match policy {
                        AddPolicy::Overwrite => fill,
                        AddPolicy::KeepExisting => {
                            (possible & !AIR) | if possible & AIR != 0 { fill } else { 0 }
                        }
                    }
                }
            };
            possible = if distance < -half_diagonal { in_shape } else { possible | in_shape };
        }
        possible & ACCEPTED != 0
    }

    /// Returns a material only if the point lies strictly on the material side of every relevant boundary.
    /// Surface candidates are instead affirmed by approaching them from a verified interior point.
    pub fn interior(&self, point: DVec3, slack: f64) -> Option<MaterialId> {
        self.interior_in(None, point, slack)
    }

    fn interior_in(&self, subset: Option<&[u32]>, point: DVec3, slack: f64) -> Option<MaterialId> {
        if self.lattice.project(point).0 >= -slack {
            return None;
        }
        let mut material = None;
        let mut undecided = false;
        for (piece, distance) in self.deciding_tail(subset, point, slack, f64::INFINITY) {
            match piece.edit {
                Edit::Cut if distance < -slack => (material, undecided) = (None, false),
                Edit::Cut if distance <= slack && material.is_some() => undecided = true,
                Edit::Add(id, policy) if distance < -slack => {
                    if policy == AddPolicy::Overwrite || (material.is_none() && !undecided) {
                        (material, undecided) = (Some(id), false);
                    } else if material == Some(id) {
                        undecided = false;
                    }
                }
                Edit::Add(id, policy) if distance <= slack && material != Some(id) => {
                    undecided |= policy == AddPolicy::Overwrite || material.is_none();
                }
                _ => {}
            }
        }
        if undecided {
            None
        } else {
            material
        }
    }
}
