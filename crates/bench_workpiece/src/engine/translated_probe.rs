//! Continuous queries for finite beams and flat cylindrical tips with unchanged orientation.
use super::ball_history::History;
use super::ball_path::roundoff;
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::types::{Aabb, MaterialId};
use glam::DVec3;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Geometry at a probe attachment point, translated without changing its unit direction.
#[derive(Clone, Copy)]
pub enum ProbeShape {
    /// Closed optical or inductive segment from the attachment point along the direction.
    Beam {
        /// Maximum detectable distance in millimetres.
        length: f64,
    },
    /// Closed cylinder centred at the attachment point, with flat end faces.
    Cylinder {
        /// Radius in millimetres.
        radius: f64,
        /// Half of the overall axial length in millimetres.
        half_height: f64,
    },
}

/// One linear probe stroke in the collision target's reference frame.
#[derive(Clone, Copy)]
pub struct TranslatedProbe {
    /// Previous attachment position in millimetres.
    pub start: DVec3,
    /// New attachment position in millimetres.
    pub end: DVec3,
    /// Unit direction of the tip axis or beam.
    pub axis: DVec3,
    /// Shape of the probe.
    pub shape: ProbeShape,
}

impl TranslatedProbe {
    fn valid(self) -> bool {
        self.start.is_finite()
            && self.end.is_finite()
            && self.axis.is_normalized()
            && match self.shape {
                ProbeShape::Beam { length } => length.is_finite() && length >= 0.0,
                ProbeShape::Cylinder { radius, half_height } => {
                    radius.is_finite() && radius > 0.0 && half_height.is_finite() && half_height > 0.0
                }
            }
    }

    /// Axis-aligned bounds enclosing the entire swept probe.
    pub fn bounds(self) -> Aabb {
        let (lower, upper) = match self.shape {
            ProbeShape::Beam { length } => {
                let reach = self.axis * length;
                (reach.min(DVec3::ZERO), reach.max(DVec3::ZERO))
            }
            ProbeShape::Cylinder { radius, half_height } => {
                let radial = (DVec3::ONE - self.axis * self.axis).max(DVec3::ZERO);
                let reach = radial.map(f64::sqrt) * radius + self.axis.abs() * half_height;
                (-reach, reach)
            }
        };
        Aabb { min: self.start.min(self.end) + lower, max: self.start.max(self.end) + upper }
    }

    // Projection intervals give tight temporal bounds for flat caps and for the thin
    // plane of a translated beam. The rounded distance check handles the corner gaps.
    fn cell_entry(self, bounds: Aabb, before: f64, slack: f64) -> Option<f64> {
        let centre = (bounds.min + bounds.max) * 0.5;
        let half = (bounds.max - bounds.min) * 0.5;
        let mut lo: f64 = 0.0;
        let mut hi = before;
        let (u, v) = self.axis.any_orthonormal_pair();
        for axis in [DVec3::X, DVec3::Y, DVec3::Z, self.axis, u, v] {
            let alignment = self.axis.dot(axis).clamp(-1.0, 1.0);
            let (start, end) = match self.shape {
                ProbeShape::Beam { length } => {
                    let reach = length * alignment;
                    (reach.min(0.0), reach.max(0.0))
                }
                ProbeShape::Cylinder { radius, half_height } => {
                    let reach = radius * (1.0 - alignment * alignment).sqrt() + half_height * alignment.abs();
                    (-reach, reach)
                }
            };
            let width = half.dot(axis.abs()) + slack;
            let projected = (centre - self.start).dot(axis);
            let near = projected - width - end;
            let far = projected + width - start;
            let velocity = (self.end - self.start).dot(axis);
            if velocity.abs() <= slack {
                if near > slack || far < -slack {
                    return None;
                }
                continue;
            }
            let a = near / velocity;
            let b = far / velocity;
            lo = lo.max(a.min(b));
            hi = hi.min(a.max(b));
            if lo > hi {
                return None;
            }
        }
        let rounded = self.first_within(centre, half.length() + slack, before, slack)?;
        Some(lo.max(rounded))
    }

    fn nearest(self, point: DVec3, fraction: f64) -> DVec3 {
        let origin = self.start.lerp(self.end, fraction);
        let offset = point - origin;
        let along = offset.dot(self.axis);
        match self.shape {
            ProbeShape::Beam { length } => origin + self.axis * along.clamp(0.0, length),
            ProbeShape::Cylinder { radius, half_height } => {
                let radial = offset - self.axis * along;
                let nearest = if radial.length_squared() > radius * radius {
                    radial.normalize() * radius
                } else {
                    radial
                };
                origin + self.axis * along.clamp(-half_height, half_height) + nearest
            }
        }
    }

    fn distance_approach(self, point: DVec3, before: f64) -> (f64, f64) {
        let distance = |t: f64| point.distance(self.nearest(point, t));
        if self.start == self.end {
            return (0.0, distance(0.0));
        }
        // Distance to the translated convex body is convex on a straight stroke.
        let (mut lo, mut hi) = (0.0, before);
        for _ in 0..80 {
            let third = (hi - lo) / 3.0;
            if distance(lo + third) <= distance(hi - third) {
                hi -= third;
            } else {
                lo += third;
            }
        }
        let candidate = (lo + hi) * 0.5;
        [0.0, candidate, before]
            .into_iter()
            .map(|t| (t, distance(t)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, distance(0.0)))
    }

    fn first_within(self, point: DVec3, radius: f64, before: f64, slack: f64) -> Option<f64> {
        if point.distance(self.nearest(point, 0.0)) <= radius {
            return Some(0.0);
        }
        let (mut hi, distance) = self.distance_approach(point, before);
        if distance > radius + slack {
            return None;
        }
        if distance >= radius {
            return Some(hi);
        }
        let mut lo = 0.0;
        for _ in 0..48 {
            let mid = (lo + hi) * 0.5;
            if point.distance(self.nearest(point, mid)) <= radius {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(hi)
    }
}

#[derive(Clone, Copy)]
struct Cell {
    entry: f64,
    id: usize,
    bounds: Aabb,
}

impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        other.entry.total_cmp(&self.entry).then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Cell {}

/// A solid or surface searched by the continuous translated probe.
pub trait ProbeTarget {
    /// A conservative bound enclosing the target.
    fn bounds(&self) -> Aabb;

    /// Whether a closed spatial cell could contain acceptable material.
    fn may_contain(&self, centre: DVec3, half_diagonal: f64) -> bool;

    /// Verifies that the point is accepted material, within floating-point roundoff.
    fn at_point(&self, point: DVec3, roundoff_mm: f64) -> Option<MaterialId>;

    /// Suggests nearby surfaces that may supply contact witnesses. Suggestions never exclude a cell.
    fn surfaces_near(&self, point: DVec3, visit: &mut dyn FnMut(DVec3));

    /// The number of spatial cells affordable for this target.
    fn cell_budget(&self) -> usize {
        32_768
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// A verified point on an accepted collision target.
pub struct ProbeContact {
    /// Fraction of the linear stroke elapsed when contact occurred.
    pub fraction: f64,
    /// Contact point in millimetres.
    pub point: DVec3,
    /// Accepted material at the point.
    pub material: MaterialId,
}

impl TranslatedProbe {
    /// Finds the first verified point of contact up to the supplied centre-path tolerance.
    /// Returns an explicit error if the bounds cannot certify either outcome.
    pub fn first_contact(
        self,
        target: &impl ProbeTarget,
        tolerance_mm: f64,
    ) -> Result<Option<ProbeContact>, WorkpieceError> {
        if !self.valid() || !tolerance_mm.is_finite() || tolerance_mm <= 0.0 {
            return Err(WorkpieceError::ProbeQueryInvalid("invalid translated probe stroke".into()));
        }
        let probe = self.bounds();
        let target_bounds = target.bounds();
        let bounds = Aabb { min: probe.min.max(target_bounds.min), max: probe.max.min(target_bounds.max) };
        if bounds.is_empty() {
            return Ok(None);
        }
        let speed = self.start.distance(self.end);
        if !speed.is_finite() || !probe.min.is_finite() || !probe.max.is_finite() {
            return Err(WorkpieceError::ProbeQueryInvalid("non-finite probe footprint".into()));
        }
        let slack = roundoff(probe.min.abs().max(probe.max.abs()).max_element());
        let tolerance = if speed == 0.0 { 1.0 } else { tolerance_mm / speed };
        let mut best: Option<ProbeContact> = None;
        let mut cells = BinaryHeap::new();
        let mut ids = 0..;
        let make_cell = |bounds: Aabb, before: f64, id: usize| {
            let centre = (bounds.min + bounds.max) * 0.5;
            let half_diagonal = centre.distance(bounds.max) + slack;
            if !target.may_contain(centre, half_diagonal) {
                return None;
            }
            let entry = self.cell_entry(bounds, before, slack)?;
            // The expanded cell is a lower bound, including roundoff in the minimizer.
            Some(Cell { entry: (entry - 1e-10).max(0.0), id, bounds })
        };
        cells.extend(make_cell(bounds, 1.0, ids.next().unwrap_or(0)));
        let mut unresolved = f64::INFINITY;
        for _ in 0..target.cell_budget() {
            let Some(cell) = cells.pop() else {
                if !unresolved.is_finite() || best.is_some_and(|hit| hit.fraction <= unresolved + tolerance) {
                    return Ok(best);
                }
                break;
            };
            if best.is_some_and(|hit| hit.fraction <= cell.entry.min(unresolved) + tolerance) {
                return Ok(best);
            }
            let centre = (cell.bounds.min + cell.bounds.max) * 0.5;
            let before = best.map_or(1.0, |hit| hit.fraction);
            let consider = |point: DVec3, best: &mut Option<ProbeContact>| {
                // A projection merely proposes a point. Check that it lies on the swept
                // sensor and that the final Boolean material survives there.
                let (at, _) = self.distance_approach(point, before);
                let projected = self.nearest(point, at);
                let Some(material) = target.at_point(projected, slack) else { return };
                let Some(fraction) = self.first_within(projected, slack, before, slack) else { return };
                if best.is_none_or(|hit| fraction < hit.fraction) {
                    *best = Some(ProbeContact { fraction, point: projected, material });
                }
            };
            consider(centre, &mut best);
            let (at, _) = self.distance_approach(centre, before);
            target.surfaces_near(self.nearest(centre, at), &mut |point| consider(point, &mut best));
            if best.is_some_and(|hit| hit.fraction <= cell.entry + tolerance) {
                continue;
            }
            let extent = cell.bounds.max - cell.bounds.min;
            let axis = (0..3).max_by(|&a, &b| extent[a].total_cmp(&extent[b])).unwrap_or(0);
            if extent[axis] <= 1e-9_f64.max(slack * 8.0) {
                unresolved = unresolved.min(cell.entry);
                continue;
            }
            let (mut upper, mut lower) = (cell.bounds.max, cell.bounds.min);
            upper[axis] = centre[axis];
            lower[axis] = centre[axis];
            let before = best.map_or(1.0, |hit| (hit.fraction - tolerance).max(0.0));
            for piece in
                [Aabb { min: cell.bounds.min, max: upper }, Aabb { min: lower, max: cell.bounds.max }]
            {
                cells.extend(make_cell(piece, before, ids.next().unwrap_or(0)));
            }
        }
        Err(WorkpieceError::ProbeQueryInvalid(
            "could not resolve continuous translated probe contact within the geometry work limit".into(),
        ))
    }
}

struct StockTarget<'a, F> {
    history: &'a History,
    accepts: F,
}

impl<F: Fn(MaterialId) -> bool> ProbeTarget for StockTarget<'_, F> {
    fn bounds(&self) -> Aabb {
        self.history.bounds
    }

    fn may_contain(&self, centre: DVec3, half_diagonal: f64) -> bool {
        self.history.may_accept(centre, half_diagonal, &self.accepts)
    }

    fn at_point(&self, point: DVec3, slack: f64) -> Option<MaterialId> {
        self.history.witness_material(point, slack, DVec3::ZERO, &self.accepts)
    }

    fn surfaces_near(&self, point: DVec3, visit: &mut dyn FnMut(DVec3)) {
        self.history.boundary_points(point, visit);
    }

    fn cell_budget(&self) -> usize {
        self.history.cell_budget(32_768)
    }
}

impl TriDexelWorkpiece {
    /// Queries a translated finite beam or a flat cylinder against the surviving edit history.
    pub fn sweep_translated_probe(
        &self,
        probe: TranslatedProbe,
        tolerance_mm: f64,
        accepts: impl Fn(MaterialId) -> bool,
    ) -> Result<Option<ProbeContact>, WorkpieceError> {
        let history = History::prepare(self, probe.bounds())?;
        probe.first_contact(&StockTarget { history: &history, accepts }, tolerance_mm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::ChangeSource;
    use crate::ops::{EditOp, InitialShape, WorkpieceConfig};
    use crate::types::TagId;
    use bench_types::SimTime;

    fn with_box(min: DVec3, max: DVec3) -> TriDexelWorkpiece {
        let mut stock = TriDexelWorkpiece::create(
            WorkpieceConfig::new("probe", DVec3::ZERO, DVec3::splat(2.0), 0.1, InitialShape::Empty),
            1,
        )
        .unwrap();
        stock
            .apply(
                &EditOp::AddBox { min, max, material: MaterialId(1), tag: TagId(0) },
                SimTime(1),
                &ChangeSource::User,
            )
            .unwrap();
        stock
    }

    #[test]
    fn translating_beam_crosses_a_submicron_feature_between_pose_samples() {
        let min = DVec3::new(0.421_313, 0.477, 0.712);
        let max = min + DVec3::new(0.000_2, 0.000_4, 0.000_4);
        let stock = with_box(min, max);
        let probe = TranslatedProbe {
            start: DVec3::new(0.11, 0.477_1, 0.9),
            end: DVec3::new(0.91, 0.477_1, 0.9),
            axis: -DVec3::Z,
            shape: ProbeShape::Beam { length: 0.4 },
        };
        let result = stock.sweep_translated_probe(probe, 0.001, |id| id == MaterialId(1)).unwrap().unwrap();
        assert!((probe.start.lerp(probe.end, result.fraction).x - min.x).abs() < 0.001);
        assert!(result.point.cmple(max + DVec3::splat(1e-10)).all());
        assert!(result.point.cmpge(min - DVec3::splat(1e-10)).all());
        let miss = TranslatedProbe {
            start: probe.start + DVec3::Y * 0.001,
            end: probe.end + DVec3::Y * 0.001,
            ..probe
        };
        assert!(stock.sweep_translated_probe(miss, 0.001, |_| true).unwrap().is_none());
        assert!(stock.sweep_translated_probe(probe, 0.001, |_| false).unwrap().is_none());
    }

    #[test]
    fn flat_cylinder_cap_passes_through_a_feature_between_lattice_rays() {
        let min = DVec3::new(0.511_3, 0.532_7, 0.624_1);
        let max = min + DVec3::new(0.000_2, 0.000_4, 0.000_4);
        let stock = with_box(min, max);
        let probe = TranslatedProbe {
            start: DVec3::new(0.5, 0.5, 0.84),
            end: DVec3::new(0.5, 0.5, 0.52),
            axis: DVec3::Z,
            shape: ProbeShape::Cylinder { radius: 0.04, half_height: 0.03 },
        };
        let expected = (probe.start.z - max.z - 0.03) / (probe.start.z - probe.end.z);
        let hit = stock.sweep_translated_probe(probe, 0.001, |_| true).unwrap().unwrap();
        assert!(((hit.fraction - expected) * 0.32).abs() < 0.001);
        assert!(hit.point.z >= min.z && hit.point.z <= max.z + 1e-10);
        let stationary = TranslatedProbe {
            start: probe.start.lerp(probe.end, 0.7),
            end: probe.start.lerp(probe.end, 0.7),
            ..probe
        };
        assert!(stock.sweep_translated_probe(stationary, 0.001, |_| true).unwrap().is_some());
    }
}
