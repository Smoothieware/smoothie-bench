//! Continuous cylinders and finite beams in the target's reference frame.
use super::rotational::first_rotational_hit;
use super::scene::{SamplePose, Scene, SensorGeometry, SurfaceHit, Volume, CONTACT_TOLERANCE_MM};
use super::sweep::{Hit, Motion};
use bench_types::Isometry3;
use bench_workpiece::engine::{ProbeShape, TranslatedProbe};
use bench_workpiece::error::WorkpieceError;
use glam::DVec3;

impl Motion<'_> {
    pub(super) fn shaped_hit<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        travel: f64,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        let (start, end) = (self.start, self.end);
        let translation = sensor.volume.translated(start, end, 0.0);
        let pose = |t| start.interpolate(end, t);
        let mut first = if let Some(stock) = scene.stock {
            let accepts = |id| {
                !sensor.conductive || scene.materials.get(id).is_some_and(|material| material.conductive)
            };
            let query = |probe: TranslatedProbe| {
                let local = relative_stroke(probe, -scene.stock_origin, -scene.stock_origin);
                stock.sweep_translated_probe(local, CONTACT_TOLERANCE_MM, accepts)
            };
            if let Some(probe) = translation {
                query(probe)?.map(|hit| {
                    (
                        hit.fraction,
                        SurfaceHit {
                            point: hit.point + scene.stock_origin,
                            body_id: scene.stock_id,
                            target: None,
                            material: Some(hit.material),
                        },
                    )
                })
            } else {
                first_rotational_hit(
                    travel,
                    1.0,
                    None,
                    |t| scene.stock_hit(sensor, pose(t), 0.0),
                    |times| {
                        let probe = enclose(sensor, pose(*times.start()), pose(*times.end()), 0.0);
                        query(probe).map(|hit| hit.is_some())
                    },
                )?
            }
        } else {
            None
        };
        for (obstacle, &previous) in scene.obstacles.iter().zip(self.obstacles) {
            if obstacle.link == carrier || (sensor.conductive && !obstacle.conductive) {
                continue;
            }
            let target = obstacle.shape;
            let detail = |point, target| SurfaceHit {
                point,
                body_id: Some(obstacle.id),
                target: Some(target),
                material: None,
            };
            let hit = if let Some(probe) = translation.filter(|_| target.pose.rotation == previous.rotation) {
                let translated = target.pose.translation - previous.translation;
                let relative = relative_stroke(probe, translated, DVec3::ZERO);
                relative.first_contact(&target, CONTACT_TOLERANCE_MM)?.map(|hit| {
                    let fraction = hit.fraction;
                    let at = target.at_pose(previous.lerp_slerp(&target.pose, fraction));
                    (fraction, detail(hit.point - translated * (1.0 - fraction), at))
                })
            } else if let (Volume::Ray(length), Some((centre, radius))) = (sensor.volume, target.sphere()) {
                if start.centre == end.centre && centre == previous.translation {
                    stationary_beam_sphere(start, end, centre, radius, length).map(|fraction| {
                        let axis = pose(fraction).direction;
                        let point =
                            start.centre + axis * (centre - start.centre).dot(axis).clamp(0.0, length);
                        (fraction, detail(point, target.at_pose(previous.lerp_slerp(&target.pose, fraction))))
                    })
                } else {
                    rotating_rigid(
                        travel,
                        first.as_ref().map_or(1.0, |hit| hit.0),
                        start,
                        end,
                        sensor,
                        target,
                        previous,
                        detail,
                    )?
                }
            } else {
                rotating_rigid(
                    travel,
                    first.as_ref().map_or(1.0, |hit| hit.0),
                    start,
                    end,
                    sensor,
                    target,
                    previous,
                    detail,
                )?
            };
            if let Some(hit) = hit {
                if first.as_ref().is_none_or(|previous| hit.0 < previous.0) {
                    first = Some(hit);
                }
            }
        }
        Ok(first)
    }
}

/// First root of the finite rotating beam's projection onto a stationary sphere.
fn stationary_beam_sphere(
    start: SamplePose,
    end: SamplePose,
    centre: DVec3,
    radius: f64,
    length: f64,
) -> Option<f64> {
    let offset = centre - start.centre;
    let tangent_sq = offset.length_squared() - radius * radius;
    if tangent_sq <= 0.0 {
        return Some(0.0);
    }
    if length <= 0.0 {
        return None;
    }
    let perpendicular = tangent_sq.sqrt();
    let projection =
        if perpendicular <= length { perpendicular } else { (tangent_sq + length * length) / (2.0 * length) };
    let along = offset.dot(start.direction);
    if along >= projection {
        return Some(0.0);
    }
    let angle = start.direction.angle_between(end.direction);
    if angle == 0.0 {
        return None;
    }
    let half = start.interpolate(end, 0.5).direction;
    let cross = (half - start.direction * half.dot(start.direction)).try_normalize()?;
    let across = offset.dot(cross);
    let amplitude = along.hypot(across);
    let roundoff = 8.0 * f64::EPSILON * amplitude.max(projection);
    if amplitude == 0.0 || projection > amplitude + roundoff {
        return None;
    }
    let width = (projection / amplitude).min(1.0).acos();
    let angle_at_peak = across.atan2(along);
    let first = (-1..=1)
        .map(|turn| angle_at_peak + f64::from(turn) * std::f64::consts::TAU - width)
        .filter(|&angle_at| angle_at >= 0.0 && angle_at <= angle)
        .min_by(f64::total_cmp)?;
    Some(first / angle)
}

#[allow(clippy::too_many_arguments)] // independent geometric inputs
fn rotating_rigid<'a>(
    travel: f64,
    limit: f64,
    start: SamplePose,
    end: SamplePose,
    sensor: SensorGeometry,
    target: super::target::Target<'a>,
    previous: Isometry3,
    detail: impl Fn(DVec3, super::target::Target<'a>) -> SurfaceHit<'a>,
) -> Result<Option<Hit<'a>>, WorkpieceError> {
    let pose = |t| start.interpolate(end, t);
    let seed = target.sphere().and_then(|(_, radius)| {
        first_spherical_tangent(
            limit,
            sensor.volume,
            pose,
            |t| previous.translation.lerp(target.pose.translation, t),
            radius,
        )
        .map(|(time, point)| {
            let at = target.at_pose(previous.lerp_slerp(&target.pose, time));
            (time, detail(point, at))
        })
    });
    first_rotational_hit(
        travel,
        limit,
        seed,
        |t| {
            let at = target.at_pose(previous.lerp_slerp(&target.pose, t));
            Ok(sensor.rigid_contact(pose(t), at)?.map(|point| detail(point, at)))
        },
        |times| {
            let (a, b) = (*times.start(), *times.end());
            let before = previous.lerp_slerp(&target.pose, a);
            let after = previous.lerp_slerp(&target.pose, b);
            let midpoint = previous.lerp_slerp(&target.pose, (a + b) * 0.5);
            let displacement = target
                .at_pose(midpoint)
                .motion_bound(Isometry3 { translation: midpoint.translation, ..before });
            let outline = enclose(sensor, pose(a), pose(b), displacement);
            let probe = relative_stroke(
                outline,
                midpoint.translation - before.translation,
                midpoint.translation - after.translation,
            );
            probe.first_contact(&target.at_pose(midpoint), CONTACT_TOLERANCE_MM).map(|hit| hit.is_some())
        },
    )
}

fn relative_stroke(probe: TranslatedProbe, start_shift: DVec3, end_shift: DVec3) -> TranslatedProbe {
    TranslatedProbe { start: probe.start + start_shift, end: probe.end + end_shift, ..probe }
}

/// A dilation of the midpoint shape encloses every axis pose in the interval.
/// Motion of a rigid target relative to its midpoint is included in the same dilation.
fn enclose(sensor: SensorGeometry, start: SamplePose, end: SamplePose, extra: f64) -> TranslatedProbe {
    let axis = start.interpolate(end, 0.5).direction;
    let padding = sensor.extent() * start.direction.angle_between(end.direction) * 0.5 + extra + 1e-10;
    let (offset, radius, half_height) = match sensor.volume {
        Volume::Ray(length) => (axis * (length * 0.5), padding, length * 0.5 + padding),
        Volume::Cylinder { radius, half_height } => (DVec3::ZERO, radius + padding, half_height + padding),
        Volume::Ball(_) => (DVec3::ZERO, padding, padding),
    };
    TranslatedProbe {
        start: start.centre + offset,
        end: end.centre + offset,
        axis,
        shape: ProbeShape::Cylinder { radius, half_height },
    }
}

/// A tangent can have no interior in time. Seed the bounded search with an actual
/// closest-pair witness at a stationary distance to a spherical target.
fn first_spherical_tangent(
    limit: f64,
    volume: Volume,
    pose: impl Fn(f64) -> SamplePose,
    sphere: impl Fn(f64) -> DVec3,
    radius: f64,
) -> Option<(f64, DVec3)> {
    let pair = |t| {
        let pose = pose(t);
        let centre = sphere(t);
        let from_axis = centre - pose.centre;
        let height = from_axis.dot(pose.direction);
        let nearest = match volume {
            Volume::Ray(length) => pose.centre + pose.direction * height.clamp(0.0, length),
            Volume::Cylinder { radius, half_height } => {
                let radial = from_axis - pose.direction * height;
                pose.centre
                    + pose.direction * height.clamp(-half_height, half_height)
                    + radial.clamp_length_max(radius)
            }
            Volume::Ball(_) => pose.centre,
        };
        (centre.distance(nearest), nearest)
    };
    for segment in 0..16 {
        let mut lo = limit * f64::from(segment) / 16.0;
        let mut hi = limit * f64::from(segment + 1) / 16.0;
        for _ in 0..64 {
            let third = (hi - lo) / 3.0;
            if pair(lo + third).0 <= pair(hi - third).0 {
                hi -= third;
            } else {
                lo += third;
            }
        }
        let t = lo + (hi - lo) * 0.5;
        let (distance, point) = pair(t);
        // A numerical allowance for the closest-pair evaluation, never the search tolerance.
        if distance <= radius + 2e-12 {
            return Some((t, point));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::probes::{geometry::Primitive, target::Target};

    #[test]
    fn rotating_beam_finds_a_narrow_fixture_between_endpoint_poses() {
        let start = SamplePose { centre: DVec3::ZERO, direction: DVec3::X, setter: None };
        let end = SamplePose { direction: DVec3::Y, ..start };
        let known = 0.379_87;
        let offset = start.interpolate(end, known).direction * 0.8;
        let target = Target::primitive(
            Primitive::Box(DVec3::splat(0.000_1)),
            Isometry3 { translation: offset, ..Isometry3::IDENTITY },
        );
        let sensor = SensorGeometry { volume: Volume::Ray(1.0), setter: false, conductive: false };
        let at = |t| sensor.rigid_contact(start.interpolate(end, t), target);
        assert!(at(0.0).unwrap().is_none());
        assert!(at(1.0).unwrap().is_none());
        let travel = std::f64::consts::FRAC_PI_2;
        let (time, hit) = first_rotational_hit(travel, 1.0, None, at, |times| {
            enclose(sensor, start.interpolate(end, *times.start()), start.interpolate(end, *times.end()), 0.0)
                .first_contact(&target, CONTACT_TOLERANCE_MM)
                .map(|hit| hit.is_some())
        })
        .unwrap()
        .unwrap();
        assert!((time - known).abs() * travel < 0.001);
        assert!(hit.distance(offset) < 0.000_2);
    }
    #[test]
    fn rotating_beam_touches_a_sphere_at_an_isolated_time() {
        let start = SamplePose { centre: DVec3::ZERO, direction: DVec3::X, setter: None };
        let end = SamplePose { direction: DVec3::Y, ..start };
        let pose = |t| start.interpolate(end, t);
        let known = 2.0_f64.sqrt() / 3.0;
        let radius = 0.1;
        let centre = pose(known).direction * 0.87 + DVec3::Z * radius;
        let volume = Volume::Ray(1.0);
        let seed = first_spherical_tangent(1.0, volume, pose, |_| centre, radius).unwrap();
        assert!((seed.0 - known).abs() < 1e-7);
        assert!((seed.1.distance(centre) - radius).abs() < 1e-12);
        assert!(first_spherical_tangent(1.0, volume, pose, |_| centre + DVec3::Z * 1e-8, radius).is_none());
        let target = Target::primitive(
            Primitive::Sphere(radius),
            Isometry3 { translation: centre, ..Isometry3::IDENTITY },
        );
        let time = stationary_beam_sphere(start, end, centre, radius, 1.0).unwrap();
        assert!((time - known).abs() < 1e-7);
        assert!(stationary_beam_sphere(start, end, centre + DVec3::Z * 1e-8, radius, 1.0).is_none());
        let point = pose(time).direction * centre.dot(pose(time).direction);
        assert!((point.distance(target.pose.translation) - radius).abs() < 1e-12);
    }
}
