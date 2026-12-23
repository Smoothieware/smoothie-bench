//! Inactive edges use the first loss of hysteresis overlap, in motion order.
use super::geometry::{intersect, Primitive};
use super::scene::{SamplePose, Scene, SensorGeometry, Volume, CONTACT_TOLERANCE_MM};
use super::stock_shapes;
use super::sweep::{rigid_ball_hit, Motion};
use super::target::Target;
use bench_types::Isometry3;
use bench_workpiece::error::WorkpieceError;
use glam::DVec3;

type Interval = (f64, f64);

impl Motion<'_> {
    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    pub(super) fn release_fraction(
        &self,
        scene: &Scene<'_, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        first: f64,
        margin: f64,
    ) -> Result<Option<f64>, WorkpieceError> {
        if let Some(intervals) = self.convex_contact_intervals(scene, sensor, carrier, margin)? {
            return Ok(first_gap(intervals, first));
        }
        let travel = self.length_bound(scene, sensor)
            + margin * 2.0 * self.start.direction.angle_between(self.end.direction);
        let first_pose = self.start.interpolate(self.end, first);
        let present =
            |pose, t| scene.hit(sensor, pose, carrier, margin, self.obstacles, t).map(|hit| hit.is_some());
        if !present(first_pose, first)? {
            return Ok(Some(first));
        }
        if travel == 0.0 || first == 1.0 {
            return Ok(None);
        }
        // At exact tangency no smaller ball can prove overlap. A fixed
        // material point inside both endpoint balls also belongs to every
        // ball between them, since the centre translates along a segment.
        if let Volume::Ball(radius) = sensor.volume {
            if !sensor.setter {
                if let Some(hit) = scene.stock_hit(sensor, self.end, margin)? {
                    let limit = radius + margin + 1e-9;
                    if hit.point.distance(first_pose.centre) <= limit
                        && hit.point.distance(self.end.centre) <= limit
                    {
                        return Ok(None);
                    }
                }
            }
        }
        let mut clear = (!present(self.end, 1.0)?).then_some(1.0);
        let mut ambiguous = None;
        let mut pending = vec![(first, 1.0)];
        for _ in 0..4096 {
            let Some((lo, hi)) = pending.pop() else {
                return if ambiguous
                    .zip(clear)
                    .is_some_and(|(lo, hi)| (hi - lo) * travel <= CONTACT_TOLERANCE_MM)
                    || ambiguous.is_none()
                {
                    Ok(clear)
                } else {
                    Err(unresolved())
                };
            };
            let earliest = ambiguous.unwrap_or(lo);
            if clear.is_some_and(|at| (at - earliest) * travel <= CONTACT_TOLERANCE_MM) {
                return Ok(clear);
            }
            let mid = lo + (hi - lo) * 0.5;
            let pose = self.start.interpolate(self.end, mid);
            let displacement = travel * (hi - lo) * 0.5;
            if scene.covers_release_interval(
                sensor,
                pose,
                carrier,
                margin,
                self.obstacles,
                mid,
                displacement,
            )? {
                continue;
            }
            if !present(pose, mid)? {
                clear = Some(mid);
                pending.push((lo, mid));
            } else if displacement <= 1e-8 || mid == lo || mid == hi {
                ambiguous.get_or_insert(lo);
            } else {
                pending.push((mid, hi));
                pending.push((lo, mid));
            }
        }
        Err(unresolved())
    }

    /// Along a relative translation the overlap of two convex bodies forms one closed interval.
    /// Retain each target's interval, since reversing the complete scene would find the last exit.
    pub(super) fn convex_contact_intervals(
        &self,
        scene: &Scene<'_, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        margin: f64,
    ) -> Result<Option<Vec<Interval>>, WorkpieceError> {
        let fixed_axis =
            self.start.direction == self.end.direction || matches!(sensor.volume, Volume::Ball(_));
        if !fixed_axis && !sensor.setter {
            return Ok(None);
        }
        let (start, end) = (self.start, self.end);
        let mut intervals = Vec::new();
        if sensor.setter {
            if let Some((target, before)) = sensor.setter_target(end).zip(start.setter) {
                if before.rotation != target.pose.rotation {
                    return Ok(None);
                }
                intervals.extend(convex_interval(
                    SensorGeometry { setter: false, volume: Volume::Ball(0.0), ..sensor },
                    start,
                    end,
                    target,
                    before,
                    margin,
                )?);
            }
            return Ok(Some(intervals));
        }
        if let Some(stock) = scene.stock {
            let extent = sensor.extent() + 2.0 * margin;
            let Some(solids) =
                stock_shapes::for_sweep(stock, scene.stock_origin, start.centre, end.centre, extent)
            else {
                return Ok(None);
            };
            for (target, material) in solids {
                if !sensor.conductive || scene.materials.get(material).is_some_and(|m| m.conductive) {
                    intervals.extend(convex_interval(sensor, start, end, target, target.pose, margin)?);
                }
            }
        }
        for (index, obstacle) in scene.obstacles.iter().enumerate() {
            if obstacle.link == carrier || (sensor.conductive && !obstacle.conductive) {
                continue;
            }
            let target = obstacle.shape;
            let before = self.obstacles.get(index).copied().unwrap_or(target.pose);
            if !target.is_convex() || before.rotation != target.pose.rotation {
                return Ok(None);
            }
            intervals.extend(convex_interval(sensor, start, end, target, before, margin)?);
        }
        Ok(Some(intervals))
    }
}

fn convex_interval(
    sensor: SensorGeometry,
    mut start: SamplePose,
    end: SamplePose,
    target: Target<'_>,
    before: Isometry3,
    margin: f64,
) -> Result<Option<Interval>, WorkpieceError> {
    start.centre += target.pose.translation - before.translation;
    if let Some(interval) = axis_box_interval(sensor.volume, start, end, target, margin) {
        return Ok(interval);
    }
    let entry = |from: SamplePose, to: SamplePose| -> Result<Option<f64>, WorkpieceError> {
        if let Volume::Ball(radius) = sensor.volume {
            Ok(rigid_ball_hit(target, target.pose, from.centre, to.centre, radius + margin).map(|hit| hit.0))
        } else {
            let Some(stroke) = sensor.volume.translated(from, to, margin) else { return Ok(None) };
            Ok(stroke.first_contact(&target, 1e-8)?.map(|hit| hit.fraction))
        }
    };
    let Some(first) = entry(start, end)? else { return Ok(None) };
    let Some(reverse) = entry(end, start)? else { return Err(unresolved()) };
    Ok(Some((first, (1.0 - reverse).max(first))))
}

/// In the box frame the matching cylinder and beam have independent axial and
/// planar constraints. Intersect their intervals without spatial subdivision.
#[allow(clippy::option_option)] // outer: not covered; inner: no release interval
fn axis_box_interval(
    volume: Volume,
    start: SamplePose,
    end: SamplePose,
    target: Target<'_>,
    margin: f64,
) -> Option<Option<Interval>> {
    let mut half = target.box_half_extent()?;
    let inverse = target.pose.inverse();
    let direction = inverse.transform_vector(start.direction);
    let axis = (0..3).max_by(|&a, &b| direction[a].abs().total_cmp(&direction[b].abs()))?;
    let sign = direction[axis].signum();
    let mut unit = DVec3::ZERO;
    unit[axis] = sign;
    if (direction - unit).length_squared() > 1e-24 {
        return None;
    }
    let (mut start, mut end) = (inverse.transform_point(start.centre), inverse.transform_point(end.centre));
    let radius = match volume {
        Volume::Ray(length) => {
            let shift = sign * (length + margin) * 0.5;
            start[axis] += shift;
            end[axis] += shift;
            half[axis] += shift.abs();
            0.0
        }
        Volume::Cylinder { radius, half_height } => {
            half[axis] += half_height + margin;
            radius + margin
        }
        Volume::Ball(_) => return None,
    };
    let scale = start.abs().max(end.abs()).max(half).max_element().max(1.0);
    let padding = f64::EPSILON * scale * 64.0 + 1e-12;
    // The fixture and probe are commonly in a translated world frame. Preserve the
    // boundary when subtracting that frame loses a few least significant bits.
    let Some(axial) = slab(start[axis], end[axis], half[axis] + padding) else {
        return Some(None);
    };
    start[axis] = 0.0;
    end[axis] = 0.0;
    let planar = Target::primitive(Primitive::Box(half), Isometry3::IDENTITY);
    let entry =
        |from, to| rigid_ball_hit(planar, planar.pose, from, to, radius).map(|(fraction, _, _)| fraction);
    Some(
        entry(start, end)
            .zip(entry(end, start))
            .and_then(|(lo, reverse)| intersect(axial, (lo, 1.0 - reverse))),
    )
}

fn slab(start: f64, end: f64, extent: f64) -> Option<Interval> {
    let movement = end - start;
    if movement == 0.0 {
        return (start.abs() <= extent).then_some((0.0, 1.0));
    }
    let a = (-extent - start) / movement;
    let b = (extent - start) / movement;
    intersect((0.0, 1.0), (a.min(b), a.max(b)))
}

fn first_gap(mut intervals: Vec<Interval>, first: f64) -> Option<f64> {
    intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = first;
    for (start, end) in intervals {
        let gap = start - covered;
        if gap > 8.0 * f64::EPSILON {
            return Some(covered);
        }
        covered = covered.max(end);
    }
    (covered < 1.0).then_some(covered)
}

fn unresolved() -> WorkpieceError {
    WorkpieceError::ProbeQueryInvalid("could not certify first probe release".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_between_convex_targets_with_both_ends_touching() {
        let start = SamplePose { centre: DVec3::ZERO, direction: DVec3::Z, setter: None };
        let end = SamplePose { centre: DVec3::X, ..start };
        let sensor = SensorGeometry { volume: Volume::Ball(0.0), setter: false, conductive: false };
        let interval = |x| {
            let target = Target::primitive(
                Primitive::Box(DVec3::new(0.2, 1.0, 1.0)),
                Isometry3 { translation: DVec3::X * x, ..Isometry3::IDENTITY },
            );
            convex_interval(sensor, start, end, target, target.pose, 0.05).unwrap().unwrap()
        };
        let intervals = vec![interval(0.141_357), interval(0.641_557), interval(1.0)];
        let release = first_gap(intervals, 0.0).unwrap();
        assert!((release - 0.391_357).abs() < 2e-9, "{release}");
        assert!(first_gap(vec![interval(0.141_357), interval(0.641_357), interval(1.0)], 0.0).is_none());
    }
    #[allow(clippy::float_cmp)] // exact values
    #[test]
    fn releases_axis_aligned_shapes_between_motor_positions_without_search() {
        let centre = DVec3::new(150.0, -150.0, 5.5);
        let target = Target::primitive(
            Primitive::Box(DVec3::new(7.0, 7.0, 2.0)),
            Isometry3 { translation: centre, ..Isometry3::IDENTITY },
        );
        let start =
            SamplePose { centre: DVec3::new(150.0, -150.0, 8.549), direction: -DVec3::Z, setter: None };
        let end = SamplePose { centre: start.centre + DVec3::Z * 0.0025, ..start };
        for volume in [Volume::Ray(1.0), Volume::Cylinder { radius: 0.36, half_height: 1.0 }] {
            let sensor = SensorGeometry { volume, setter: false, conductive: false };
            let interval = convex_interval(sensor, start, end, target, target.pose, 0.05).unwrap().unwrap();
            assert_eq!(interval.0, 0.0);
            assert!((interval.1 - 0.4).abs() < 1e-8, "{interval:?}");
        }
    }
}
