//! Continuous line intersections against the same constructive stock history as the axis ray oracle.
use super::{ray_edit::cylinder_body, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::ops::{EditOp, InitialShape};
use crate::ray_ops::AddPolicy;
use crate::stamp::{PreparedBody, Ranges};
use crate::sweep::{plan_substeps, sweep_items};
use crate::types::{Aabb, MaterialId};
use glam::DVec3;

#[derive(Clone, Copy)]
struct MaterialRange {
    start: f64,
    end: f64,
    material: MaterialId,
}

struct Line {
    origin: DVec3,
    direction: DVec3,
    span: (f64, f64),
}

impl Line {
    fn clip(&self, bounds: Aabb) -> Option<(f64, f64)> {
        let (mut lo, mut hi) = self.span;
        for axis in 0..3 {
            let origin = self.origin[axis];
            let direction = self.direction[axis];
            if direction.abs() < 1e-15 {
                if origin < bounds.min[axis] || origin > bounds.max[axis] {
                    return None;
                }
                continue;
            }
            let first = (bounds.min[axis] - origin) / direction;
            let last = (bounds.max[axis] - origin) / direction;
            lo = lo.max(first.min(last));
            hi = hi.min(first.max(last));
        }
        (lo <= hi).then_some((lo, hi))
    }

    fn ranges(&self, body: &PreparedBody, out: &mut Ranges) {
        body.line_ranges(self.origin, self.direction, self.span, out);
    }
}

fn subtract(material: &mut Vec<MaterialRange>, (start, end): (f64, f64)) {
    // A merely tangent cutting tool removes no interval along the query line.
    if end <= start {
        return;
    }
    let mut extra = Vec::new();
    material.retain_mut(|old| {
        if old.end < start || old.start > end {
            return true;
        }
        let keep_left = old.start < start;
        let keep_right = old.end > end;
        if keep_left && keep_right {
            extra.push(MaterialRange { start: end, ..*old });
        }
        if keep_left {
            old.end = start;
        } else if keep_right {
            old.start = end;
        }
        keep_left || keep_right
    });
    material.extend(extra);
}

#[allow(clippy::float_cmp)] // Exact equality is intended: both sides are copies of one stored value.
fn add(material: &mut Vec<MaterialRange>, span: (f64, f64), id: MaterialId, policy: AddPolicy) {
    let (start, end) = span;
    if policy == AddPolicy::Overwrite {
        subtract(material, span);
        material.push(MaterialRange { start, end, material: id });
        return;
    }
    material.sort_unstable_by(|a, b| a.start.total_cmp(&b.start));
    let mut cursor = start;
    let mut gaps = Vec::new();
    for old in material.iter() {
        if old.end < cursor {
            continue;
        }
        if old.start > end {
            break;
        }
        if old.start > cursor {
            gaps.push(MaterialRange { start: cursor, end: old.start, material: id });
        }
        cursor = cursor.max(old.end);
    }
    if cursor < end
        || (cursor == end && start == end && !material.iter().any(|old| old.start <= start && old.end >= end))
    {
        gaps.push(MaterialRange { start: cursor, end, material: id });
    }
    material.extend(gaps);
}

impl TriDexelWorkpiece {
    /// Finds the first accepted material on a continuous segment. No grid sampling or lattice snapping is
    /// used. Milling uses the same prepared sweeps and stamps as the axis oracle.
    pub fn first_material_along(
        &self,
        origin: DVec3,
        direction: DVec3,
        length: f64,
        accepts: impl Fn(MaterialId) -> bool,
    ) -> Result<Option<(f64, MaterialId)>, WorkpieceError> {
        Ok(self
            .material_along(origin, direction, length)?
            .into_iter()
            .filter(|span| accepts(span.material))
            .min_by(|a, b| a.start.total_cmp(&b.start))
            .map(|span| (span.start, span.material)))
    }

    /// A material ball around a point on the segment certifies that moving the point
    /// by at most this radius cannot break beam contact.
    pub fn line_has_material_ball(
        &self,
        origin: DVec3,
        direction: DVec3,
        length: f64,
        radius: f64,
        accepts: impl Fn(MaterialId) -> bool,
    ) -> Result<bool, WorkpieceError> {
        let direction = direction.normalize_or_zero();
        let range = self.material_along(origin, direction, length)?;
        let end = origin + direction * length;
        let pad = DVec3::splat(radius);
        let bounds = Aabb { min: origin.min(end) - pad, max: origin.max(end) + pad };
        let history = super::ball_history::History::prepare(self, bounds)?;
        Ok(range.iter().filter(|span| accepts(span.material)).any(|span| {
            [0.25, 0.5, 0.75].into_iter().any(|t| {
                let point = origin + direction * (span.start + (span.end - span.start) * t);
                history.interior(point, radius).is_some_and(&accepts)
            })
        }))
    }

    fn material_along(
        &self,
        origin: DVec3,
        direction: DVec3,
        length: f64,
    ) -> Result<Vec<MaterialRange>, WorkpieceError> {
        if !self.has_oracle_history() {
            return Err(WorkpieceError::LogTruncated("stock has no reconstructible edit history".into()));
        }
        let Some(direction) = direction.try_normalize() else { return Ok(Vec::new()) };
        let lattice = Aabb { min: self.dims.origin, max: self.dims.origin + self.dims.extent };
        let mut line = Line { origin, direction, span: (0.0, length) };
        let Some(span) = line.clip(lattice) else { return Ok(Vec::new()) };
        // Clip the answer after applying cuts. A point query (or a segment
        // ending on the blank) otherwise turns every cut into a tangent.
        let pad = self.dims.pitch;
        line.span = (span.0 - pad, span.1 + pad);
        line.span = line.clip(lattice).unwrap_or(span);
        let last = (self.ops.len() as u64).saturating_sub(1);
        let reset = self.ops.last_reset_at_or_before(last);
        if self.ops.truncated_before().is_some_and(|before| reset < before) {
            return Err(WorkpieceError::LogTruncated(format!("op {reset} was dropped from the op log")));
        }
        let mut material = Vec::new();
        let mut ranges = Ranges::new();
        for logged in self.ops.range(reset, last) {
            if logged.bbox.is_some_and(|box_| line.clip(box_).is_none()) {
                continue;
            }
            match logged.op.as_ref() {
                EditOp::Reset { shape } => initial_ranges(&line, shape, self.dims.origin, &mut material),
                EditOp::SubtractBox { min, max } => {
                    if let Some(span) = line.clip(Aabb { min: *min, max: *max }) {
                        subtract(&mut material, span);
                    }
                }
                EditOp::SubtractBoxes { boxes } => {
                    for span in boxes.iter().filter_map(|bounds| line.clip(*bounds)) {
                        subtract(&mut material, span);
                    }
                }
                EditOp::AddBox { min, max, material: id, .. } => {
                    if let Some(span) = line.clip(Aabb { min: *min, max: *max }) {
                        add(&mut material, span, *id, AddPolicy::Overwrite);
                    }
                }
                EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
                    let deposit = match logged.op.as_ref() {
                        EditOp::Add { params, .. } => Some((params.material, params.policy)),
                        _ => None,
                    };
                    let path = &sweep.path;
                    let plan = plan_substeps(
                        &path.start,
                        &path.end,
                        path.max_substep_mm,
                        self.dims.pitch,
                        sweep.body.bounding_radius(),
                    )?;
                    for (body, bounds) in
                        sweep_items(&sweep.body, &path.start, &path.end, &plan, deposit.is_none())
                    {
                        if line.clip(bounds).is_none() {
                            continue;
                        }
                        line.ranges(&body, &mut ranges);
                        for &span in &ranges {
                            if let Some((id, policy)) = deposit {
                                add(&mut material, span, id, policy);
                            } else {
                                subtract(&mut material, span);
                            }
                        }
                    }
                }
                EditOp::Refixture { .. } | EditOp::LayerOp { .. } | EditOp::DeleteConnectedBody { .. } => {}
            }
        }
        material.retain_mut(|range| {
            range.start = range.start.max(span.0);
            range.end = range.end.min(span.1);
            range.start <= range.end
        });
        Ok(material)
    }
}

fn initial_ranges(
    line: &Line,
    shape: &InitialShape,
    lattice_origin: DVec3,
    material: &mut Vec<MaterialRange>,
) {
    let mut push = |(start, end), id| material.push(MaterialRange { start, end, material: id });
    match shape {
        InitialShape::Block { material } => push(line.span, *material),
        InitialShape::BlockWithOffset { min, max, material } => {
            if let Some(span) = line.clip(Aabb { min: *min, max: *max }) {
                push(span, *material);
            }
        }
        InitialShape::Cylinder { axis, center, radius, length, material } => {
            let (body, pose) = cylinder_body(*axis, *center, *radius, *length);
            let mut ranges = Ranges::new();
            line.ranges(&PreparedBody::new(&body, &pose.body(), false), &mut ranges);
            for span in ranges {
                push(span, *material);
            }
        }
        InitialShape::OrientedBody { body, pose, material } => {
            let mut ranges = Ranges::new();
            line.ranges(&PreparedBody::new(body, &pose.body(), false), &mut ranges);
            for span in ranges {
                push(span, *material);
            }
        }
        InitialShape::Mesh { mesh, material } | InitialShape::PlacedMesh { mesh, material, .. } => {
            let offset = match shape {
                InitialShape::PlacedMesh { origin, .. } => *origin,
                _ => lattice_origin,
            };
            let mut ranges = Vec::new();
            mesh.line_ranges(line.origin - offset, line.direction, &mut ranges);
            for (start, end) in ranges {
                let span = (start.max(line.span.0), end.min(line.span.1));
                if span.0 <= span.1 {
                    push(span, *material);
                }
            }
        }
        InitialShape::Empty | InitialShape::FromHeightmap { .. } | InitialShape::FromWorkpieceFile { .. } => {
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::ChangeSource;
    use crate::ops::{AddParams, StampSweep, SweepPath, WorkpieceConfig};
    use crate::stamp::StampBody;
    use crate::sweep::Pose;
    use crate::tool_profile::ToolProfile;
    use crate::types::TagId;
    use bench_types::SimTime;

    #[test]
    fn cut_reaches_original_face_even_for_a_point_query() {
        let cfg = WorkpieceConfig::new(
            "pocket",
            DVec3::ZERO,
            DVec3::splat(4.0),
            0.1,
            InitialShape::Block { material: MaterialId(1) },
        );
        let mut stock = TriDexelWorkpiece::create(cfg, 1).unwrap();
        let cut = EditOp::SubtractBox { min: DVec3::ONE, max: DVec3::new(3.0, 3.0, 4.0) };
        stock.apply(&cut, SimTime(1), &ChangeSource::User).unwrap();
        let point = DVec3::splat(2.0);
        assert!(stock.first_material_along(point, DVec3::X, 0.0, |_| true).unwrap().is_none());
        let above = point + 3.0 * DVec3::Z;
        assert!(stock.first_material_along(above, -DVec3::Z, 1.0, |_| true).unwrap().is_none());
        let hit = stock.first_material_along(above, -DVec3::Z, 5.0, |_| true).unwrap().unwrap();
        assert!((hit.0 - 4.0).abs() < 1e-9);
    }

    #[test]
    fn an_oblique_line_finds_a_thin_revolved_deposit_and_a_milled_gap() {
        let cfg = WorkpieceConfig::new("line", DVec3::ZERO, DVec3::splat(4.0), 0.1, InitialShape::Empty);
        let mut stock = TriDexelWorkpiece::create(cfg, 1).unwrap();
        let material = MaterialId(1);
        let deposit_at = DVec3::new(1.023, 0.977, 1.0);
        let pose = Pose::new(deposit_at, DVec3::Z);
        let add = EditOp::Add {
            sweep: StampSweep {
                body: StampBody::revolved(ToolProfile::flat(0.006, 1.0, 0.0, 1.0)),
                path: SweepPath { start: pose, end: pose, max_substep_mm: 0.025 },
                tag: TagId(0),
            },
            params: AddParams { material, policy: AddPolicy::KeepExisting, flags: 0 },
        };
        stock.apply(&add, SimTime(1), &ChangeSource::User).unwrap();
        let direction = DVec3::new(1.0, 0.37, 0.25).normalize();
        let centre = deposit_at + DVec3::Z * 0.5;
        let start = centre - direction * 0.5;
        let hit = stock.first_material_along(start, direction, 1.0, |_| true).unwrap().unwrap();
        assert_eq!(hit.1, material);
        assert!((0.496..0.5).contains(&hit.0));
        let cut = EditOp::SubtractBox { min: centre - DVec3::splat(0.02), max: centre + DVec3::splat(0.02) };
        stock.apply(&cut, SimTime(2), &ChangeSource::User).unwrap();
        assert!(stock.first_material_along(start, direction, 1.0, |_| true).unwrap().is_none());
    }
}
