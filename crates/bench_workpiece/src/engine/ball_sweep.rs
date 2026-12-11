//! Continuous spherical probing of constructive stock. A material witness gives an upper bound on
//! first contact. Spatial cells can be discarded only by a geometric separation or a Boolean proof.
use super::{
    ball_history::History,
    ball_path::{roundoff, BallPath},
    SphereContact, TriDexelWorkpiece,
};
use crate::error::WorkpieceError;
use crate::types::{Aabb, MaterialId};
use glam::DVec3;
use std::{cmp::Ordering, collections::BinaryHeap};

/// Finest spatial resolution attempted when opposing boundaries make membership ambiguous.
const MIN_CELL_MM: f64 = 1e-9;
const MAX_CELLS: usize = 65_536;

#[derive(Clone, Copy)]
struct Cell {
    at: f64,
    bounds: Aabb,
    id: usize,
}

impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        other.at.total_cmp(&self.at).then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Cell {}

struct Query<'a, F> {
    history: &'a History,
    accepts: F,
    path: BallPath,
    slack: f64,
    best: Option<(f64, SphereContact)>,
}

impl<F: Fn(MaterialId) -> bool> Query<'_, F> {
    fn witness(&mut self, point: DVec3) {
        let Some(at) = self.path.first_point(point) else { return };
        let centre = self.path.point(at);
        let distance = centre.distance(point);
        if self.best.is_some_and(|(best, hit)| {
            at.total_cmp(&best).then_with(|| distance.total_cmp(&hit.distance_mm)).is_ge()
        }) {
            return;
        }
        let inward = (point - centre).normalize_or_zero();
        let material = self.history.witness_material(point, self.slack, inward, &self.accepts);
        if let Some(material) = material {
            self.best = Some((at, SphereContact { point_mm: point, distance_mm: distance, material }));
        }
    }

    fn inspect(&mut self, point: DVec3) {
        self.witness(point);
        // A boundary point matters only within the ball's reach of the path, so pieces farther than that
        // from `point` (itself `off_path` from the path) cannot produce a witness.
        let nearest =
            self.path.point((point - self.path.start).dot(self.path.direction).clamp(0.0, self.path.length));
        let reach = self.path.radius + point.distance(nearest) + 4.0 * self.slack;
        let history = self.history;
        history.boundary_points_within(point, reach, |surface| self.witness(surface));
    }

    fn limit(&self, tolerance: f64) -> f64 {
        self.best.map_or(self.path.length, |(at, _)| (at - tolerance).max(0.0))
    }

    fn finished(&self, earliest: f64, tolerance: f64) -> bool {
        self.best.is_some() && earliest >= self.limit(tolerance)
    }
}

fn intersect(a: Aabb, b: Aabb) -> Aabb {
    Aabb { min: a.min.max(b.min), max: a.max.min(b.max) }
}

fn split(bounds: Aabb, centre: DVec3) -> [Aabb; 2] {
    let extent = bounds.max - bounds.min;
    let axis = (0..3).max_by(|&a, &b| extent[a].total_cmp(&extent[b])).unwrap_or(0);
    let (mut max, mut min) = (bounds.max, bounds.min);
    max[axis] = centre[axis];
    min[axis] = centre[axis];
    [Aabb { min: bounds.min, max }, Aabb { min, max: bounds.max }]
}

impl TriDexelWorkpiece {
    /// Finds an accepted material contact for a ball swept from `start` to `end` in part coordinates.
    /// The returned fraction is within `tolerance_mm` of the first possible contact along the centre path.
    /// A stationary ball returns fraction zero and a representative contact point. No stored lattice
    /// ray, mesh level or screen-space tolerance is used.
    ///
    /// # Errors
    /// Invalid parameters, lost edit history and geometry that cannot be certified within the
    /// query's work limit are reported explicitly.
    pub fn sweep_ball(
        &self,
        start: DVec3,
        end: DVec3,
        radius_mm: f64,
        tolerance_mm: f64,
        accepts: impl Fn(MaterialId) -> bool,
    ) -> Result<Option<(f64, SphereContact)>, WorkpieceError> {
        if !start.is_finite()
            || !end.is_finite()
            || !radius_mm.is_finite()
            || radius_mm <= 0.0
            || !tolerance_mm.is_finite()
            || tolerance_mm <= 0.0
        {
            return Err(WorkpieceError::ProbeQueryInvalid("invalid ball sweep".into()));
        }
        let path = BallPath::new(start, end, radius_mm);
        if !path.length.is_finite() {
            return Err(WorkpieceError::ProbeQueryInvalid("non-finite ball travel".into()));
        }
        let slack = roundoff(start.abs().max(end.abs()).max_element().max(radius_mm));
        let footprint = path.bounds(path.length);
        if !footprint.min.is_finite() || !footprint.max.is_finite() {
            return Err(WorkpieceError::ProbeQueryInvalid("non-finite ball footprint".into()));
        }
        let history = History::prepare(self, footprint)?;
        let bounds = intersect(footprint, history.bounds);
        if bounds.is_empty() {
            return Ok(None);
        }
        let entries = history.entries(path, &accepts);
        let Some(first) = entries.iter().map(|&(at, _)| at).min_by(f64::total_cmp) else { return Ok(None) };
        let mut query = Query { history: &history, accepts, path, slack, best: None };
        // Try the geometric entry of each deposited primitive and the projections of the
        // path ends onto all boundaries. A cavity wall, for example, is exposed by a cut.
        for (_, point) in entries {
            query.witness(point);
        }
        for at in [first, path.length, (first + path.length) * 0.5] {
            if !query.finished(first, tolerance_mm) {
                query.inspect(path.point(at));
            }
        }
        let finish = |query: Query<'_, _>| {
            Ok(query.best.map(|(at, hit)| (if path.length == 0.0 { 0.0 } else { at / path.length }, hit)))
        };
        if query.finished(first, tolerance_mm)
            || history.clear_prefix(path, query.limit(tolerance_mm), slack, &query.accepts)
        {
            return finish(query);
        }
        let mut cells = BinaryHeap::new();
        if let Some(at) = path.first_box(bounds, (first - slack).max(0.0), query.limit(tolerance_mm)) {
            cells.push(Cell { at, bounds, id: 0 });
        }
        let mut next_id = 1;
        let mut ambiguous = f64::INFINITY;
        let budget = history.cell_budget(MAX_CELLS);
        for _ in 0..budget {
            let Some(cell) = cells.pop() else {
                if !ambiguous.is_finite() || query.finished(ambiguous, tolerance_mm) {
                    return finish(query);
                }
                break;
            };
            if query.finished(cell.at.min(ambiguous), tolerance_mm) {
                return finish(query);
            }
            let centre = (cell.bounds.min + cell.bounds.max) * 0.5;
            let diagonal = centre.distance(cell.bounds.max);
            if !history.may_accept(centre, diagonal + slack, &query.accepts) {
                continue;
            }
            let nearest_at = (centre - start).dot(path.direction).clamp(cell.at, path.length);
            let point = path.point(nearest_at).clamp(cell.bounds.min, cell.bounds.max);
            query.inspect(point);
            if diagonal < 0.01 && !query.finished(cell.at, tolerance_mm) {
                history.seam_points(point, centre, diagonal + slack, slack, |candidate| {
                    query.witness(candidate);
                });
            }
            if query.finished(cell.at, tolerance_mm) {
                continue;
            }
            if diagonal <= MIN_CELL_MM.max(slack * 8.0) {
                ambiguous = ambiguous.min(cell.at);
                continue;
            }
            for bounds in split(cell.bounds, centre) {
                let limit = query.limit(tolerance_mm);
                if cell.at <= limit {
                    if let Some(at) = path.first_box(bounds, cell.at, limit) {
                        cells.push(Cell { at, bounds, id: next_id });
                        next_id += 1;
                    }
                }
            }
        }
        Err(WorkpieceError::ProbeQueryInvalid(
            "could not resolve continuous ball contact within the geometry work limit".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::ChangeSource;
    use crate::ops::{AddParams, EditOp, InitialShape, StampSweep, SweepPath, WorkpieceConfig};
    use crate::ray_ops::AddPolicy;
    use crate::stamp::StampBody;
    use crate::sweep::Pose;
    use crate::tool_profile::ToolProfile;
    use crate::types::TagId;
    use bench_types::SimTime;

    fn workpiece(shape: InitialShape) -> TriDexelWorkpiece {
        TriDexelWorkpiece::create(WorkpieceConfig::new("ball", DVec3::ZERO, DVec3::splat(4.0), 0.1, shape), 1)
            .unwrap()
    }

    #[allow(clippy::needless_pass_by_value)] // Test helper: every caller builds the edit inline.
    fn apply(stock: &mut TriDexelWorkpiece, edit: EditOp) {
        stock.apply(&edit, SimTime(stock.op_log().len() as u64), &ChangeSource::User).unwrap();
    }

    fn stamp(tip: DVec3, direction: DVec3, diameter: f64) -> StampSweep {
        let pose = Pose::new(tip, direction);
        StampSweep {
            body: StampBody::revolved(ToolProfile::flat(diameter, 0.5, 0.0, 0.5)),
            path: SweepPath { start: pose, end: pose, max_substep_mm: 0.025 },
            tag: TagId(0),
        }
    }

    #[test]
    fn tilted_thin_deposit_tangency_survives_a_cut_and_rejected_overwrite() {
        let mut stock = workpiece(InitialShape::Empty);
        let material = MaterialId(1);
        let centre = DVec3::new(1.043, 1.027, 1.011);
        let axis = DVec3::new(0.31, 0.22, 0.91).normalize();
        let out = axis.cross(DVec3::Y).normalize();
        let travel = axis.cross(out).normalize();
        let body_radius = 0.003;
        let probe_radius = 0.15;
        let sweep = stamp(centre - axis * 0.25, axis, 2.0 * body_radius);
        apply(
            &mut stock,
            EditOp::Add {
                sweep: sweep.clone(),
                params: AddParams { material, policy: AddPolicy::KeepExisting, flags: 0 },
            },
        );
        apply(
            &mut stock,
            EditOp::SubtractBox { min: DVec3::new(0.9, 0.9, 1.12), max: DVec3::new(1.2, 1.2, 1.2) },
        );
        apply(
            &mut stock,
            EditOp::AddBox {
                min: DVec3::new(0.9, 0.9, 1.1),
                max: DVec3::new(1.2, 1.2, 1.15),
                material: MaterialId(2),
                tag: TagId(0),
            },
        );
        let tangent = centre + out * (body_radius + probe_radius);
        let start = tangent - travel * 0.377;
        let end = tangent + travel * 0.521;
        let query = |stock: &TriDexelWorkpiece, offset: DVec3| {
            stock.sweep_ball(start + offset, end + offset, probe_radius, 0.001, |id| id == material)
        };
        let (at, contact) = query(&stock, DVec3::ZERO).unwrap().unwrap();
        assert!((at * 0.898 - 0.377).abs() < 0.001, "fraction: {at}");
        assert!(contact.point_mm.distance(centre + out * body_radius) < 1e-5);
        assert_eq!(contact.material, material);
        assert!(query(&stock, out * 0.000_01).unwrap().is_none());

        apply(&mut stock, EditOp::Subtract { sweep });
        assert!(query(&stock, DVec3::ZERO).unwrap().is_none());
    }

    #[test]
    fn a_ball_grazes_the_rim_left_by_a_cut() {
        let mut stock = workpiece(InitialShape::Empty);
        let material = MaterialId(1);
        let axis = DVec3::new(1.063, 1.027, 1.011);
        let body_radius = 0.031;
        apply(
            &mut stock,
            EditOp::Add {
                sweep: stamp(axis - DVec3::Z * 0.25, DVec3::Z, 2.0 * body_radius),
                params: AddParams { material, policy: AddPolicy::Overwrite, flags: 0 },
            },
        );
        apply(
            &mut stock,
            EditOp::SubtractBox { min: axis - DVec3::splat(0.3), max: axis + DVec3::new(0.0, 0.3, 0.3) },
        );
        let radius = 0.05;
        let start = axis - DVec3::new(radius, 0.119, 0.0);
        let end = axis + DVec3::new(-radius, 0.077, 0.0);
        let query = |offset: DVec3| stock.sweep_ball(start + offset, end + offset, radius, 0.001, |_| true);
        let (fraction, hit) = query(DVec3::ZERO).unwrap().unwrap();
        assert!((fraction * 0.196 - 0.088).abs() < 0.001, "fraction: {fraction}");
        assert!(hit.point_mm.distance(axis - DVec3::Y * body_radius) < 0.001);
        assert_eq!(hit.material, material);
        assert!(query(-DVec3::X * 0.000_01).unwrap().is_none());
    }

    #[test]
    fn a_milled_floor_returns_the_first_swept_ball_contact() {
        let material = MaterialId(1);
        let mut stock = workpiece(InitialShape::Block { material });
        let mut sweep = stamp(DVec3::new(1.0, 2.0, 1.0), DVec3::Z, 1.5);
        sweep.path.end = Pose::new(DVec3::new(3.0, 2.0, 1.0), DVec3::Z);
        apply(&mut stock, EditOp::Subtract { sweep });
        let start = DVec3::new(1.9, 2.07, 1.26);
        let end = start - DVec3::Z * 0.11;
        let (at, contact) = stock.sweep_ball(start, end, 0.2, 0.001, |_| true).unwrap().unwrap();
        assert!((at * 0.11 - 0.06).abs() < 1e-9);
        assert!((contact.point_mm.z - 1.0).abs() < 1e-9);
        assert_eq!(contact.material, material);
        assert!(stock.sweep_ball(start, start, 0.2, 0.001, |_| true).unwrap().is_none());
    }
}
