//! Finds a first contact along a sampled probe motion, including when both endpoint samples are in air.
use super::rotational::moving_ball_hit;
use super::scene::{
    obstacle_at, stock_span, SamplePose, Scene, SensorGeometry, SurfaceHit, Volume, CONTACT_TOLERANCE_MM,
};
use super::target::Target;
use bench_types::Isometry3;
use bench_workpiece::error::WorkpieceError;
use bench_workpiece::types::Axis;
use glam::DVec3;

pub(super) type Hit<'a> = (f64, SurfaceHit<'a>);

pub(super) struct Motion<'a> {
    pub start: SamplePose,
    pub end: SamplePose,
    pub obstacles: &'a [Isometry3],
}

impl Motion<'_> {
    /// Apply a contact query to a subrange, using both fixture poses from that range.
    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    pub(super) fn hit_between<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        (first, last): (f64, f64),
        margin: f64,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        let start = self.start.interpolate(self.end, first);
        if first == last {
            return Ok(scene
                .hit(sensor, start, carrier, margin, self.obstacles, first)?
                .map(|hit| (first, hit)));
        }
        if first == 0.0 && last == 1.0 {
            return self.hit_with_margin(scene, sensor, carrier, margin);
        }
        let before: Vec<_> = scene
            .obstacles
            .iter()
            .enumerate()
            .map(|(index, obstacle)| obstacle_at(obstacle.shape, self.obstacles.get(index), first).pose)
            .collect();
        let after: Vec<_> = scene
            .obstacles
            .iter()
            .enumerate()
            .map(|(index, obstacle)| {
                let shape = obstacle_at(obstacle.shape, self.obstacles.get(index), last);
                super::scene::Obstacle { shape, ..*obstacle }
            })
            .collect();
        let clipped = Motion { start, end: self.start.interpolate(self.end, last), obstacles: &before };
        let clipped_scene = Scene { obstacles: &after, ..*scene };
        Ok(clipped
            .hit_with_margin(&clipped_scene, sensor, carrier, margin)?
            .map(|(time, hit)| (first + (last - first) * time, hit)))
    }

    fn hit_with_margin<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        margin: f64,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        if sensor.setter && margin > 0.0 {
            let Some((target, old)) = sensor.setter_target(self.end).zip(self.start.setter) else {
                return Ok(None);
            };
            return Ok(rigid_contact_along(target, old, self.start.centre, self.end.centre, margin)?.map(
                |(time, point, target)| {
                    (time, SurfaceHit { point, body_id: None, target: Some(target), material: None })
                },
            ));
        }
        let sensor = sensor.with_margin(margin);
        self.hit(scene, sensor, carrier, self.length_bound(scene, sensor))
    }

    pub(super) fn length_bound(&self, scene: &Scene<'_, '_>, sensor: SensorGeometry) -> f64 {
        let target = scene
            .obstacles
            .iter()
            .zip(self.obstacles)
            .map(|(obstacle, &before)| obstacle.shape.motion_bound(before));
        let setter = sensor
            .setter_target(self.end)
            .zip(self.start.setter)
            .map(|(target, before)| target.motion_bound(before));
        self.start.centre.distance(self.end.centre)
            + sensor.extent() * self.start.direction.angle_between(self.end.direction)
            + target.chain(setter).fold(0.0_f64, f64::max)
    }

    pub(super) fn hit<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        travel: f64,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        if scene.clearance(sensor, self.end, carrier).is_none_or(|gap| gap > travel + 1e-9) {
            return Ok(None);
        }
        if !sensor.setter && matches!(sensor.volume, Volume::Ray(_) | Volume::Cylinder { .. }) {
            return self.shaped_hit(scene, sensor, carrier, travel);
        }
        self.analytic_hit(scene, sensor, carrier, true)
    }

    pub(super) fn analytic_hit<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        carrier: &str,
        confirm_stock: bool,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        let radius = match sensor.volume {
            Volume::Ball(radius) => radius,
            _ if sensor.setter => 0.0,
            _ => return Ok(None),
        };
        if sensor.setter {
            let Some((target, old)) = sensor.setter_target(self.end).zip(self.start.setter) else {
                return Ok(None);
            };
            let hit = rigid_contact_along(target, old, self.start.centre, self.end.centre, 0.0)?.map(
                |(time, point, target)| {
                    (time, SurfaceHit { point, body_id: None, target: Some(target), material: None })
                },
            );
            return Ok(hit);
        }
        let mut first = self.stock_hit(scene, sensor, radius, confirm_stock)?;
        for (obstacle, &previous) in scene.obstacles.iter().zip(self.obstacles) {
            if obstacle.link == carrier || (sensor.conductive && !obstacle.conductive) {
                continue;
            }
            if let Some((time, point, target)) =
                rigid_contact_along(obstacle.shape, previous, self.start.centre, self.end.centre, radius)?
            {
                if first.as_ref().is_none_or(|hit| time < hit.0) {
                    first = Some((
                        time,
                        SurfaceHit {
                            point,
                            body_id: Some(obstacle.id),
                            target: Some(target),
                            material: None,
                        },
                    ));
                }
            }
        }
        Ok(first)
    }

    fn stock_hit<'a>(
        &self,
        scene: &Scene<'a, '_>,
        sensor: SensorGeometry,
        radius: f64,
        confirm_stock: bool,
    ) -> Result<Option<Hit<'a>>, WorkpieceError> {
        let Some(stock) = scene.stock else { return Ok(None) };
        let motion = self.end.centre - self.start.centre;
        let start = self.start.centre - scene.stock_origin;
        let accepts =
            |id| !sensor.conductive || scene.materials.get(id).is_some_and(|material| material.conductive);
        if let Some((target, material)) = scene.stock_mesh {
            return Ok(accepts(material)
                .then(|| {
                    let (time, point, target) =
                        rigid_ball_hit(target, target.pose, self.start.centre, self.end.centre, radius)?;
                    Some((
                        time,
                        SurfaceHit {
                            point,
                            body_id: scene.stock_id,
                            target: Some(target),
                            material: Some(material),
                        },
                    ))
                })
                .flatten());
        }
        if let Some(solids) = super::stock_shapes::for_sweep(
            stock,
            scene.stock_origin,
            self.start.centre,
            self.end.centre,
            radius,
        ) {
            return Ok(solids
                .into_iter()
                .filter(|(_, material)| accepts(*material))
                .filter_map(|(target, material)| {
                    let (time, point, target) =
                        rigid_ball_hit(target, target.pose, self.start.centre, self.end.centre, radius)?;
                    Some((
                        time,
                        SurfaceHit {
                            point,
                            body_id: scene.stock_id,
                            target: Some(target),
                            material: Some(material),
                        },
                    ))
                })
                .min_by(|first, second| first.0.total_cmp(&second.0)));
        }
        if radius == 0.0 && motion != DVec3::ZERO {
            let length = motion.length();
            return Ok(stock.first_material_along(start, motion, length, accepts)?.map(
                |(distance, material)| {
                    (
                        distance / length,
                        SurfaceHit {
                            point: self.start.centre + motion * (distance / length),
                            body_id: scene.stock_id,
                            target: None,
                            material: Some(material),
                        },
                    )
                },
            ));
        }
        if confirm_stock {
            if radius == 0.0 {
                return Ok(scene.stock_hit(sensor, self.start, 0.0)?.map(|hit| (0.0, hit)));
            }
            return Ok(stock.sweep_ball(start, start + motion, radius, CONTACT_TOLERANCE_MM, accepts)?.map(
                |(time, hit)| {
                    (
                        time,
                        SurfaceHit {
                            point: hit.point_mm + scene.stock_origin,
                            body_id: scene.stock_id,
                            target: None,
                            material: Some(hit.material),
                        },
                    )
                },
            ));
        }
        let Some(axis) = Axis::ALL.into_iter().find(|&axis| {
            let (u, v) = axis.plane_axes();
            axis.coord(motion) != 0.0 && u.coord(motion) == 0.0 && v.coord(motion) == 0.0
        }) else {
            return Ok(None);
        };
        let offset = axis.coord(motion);
        let direction = offset.signum();
        let span = (-radius + offset.min(0.0), radius + offset.max(0.0));
        let forward = direction * radius;
        let point = stock_span(stock, axis, start, span, forward, accepts)?;
        Ok(point.map(|(point, material)| {
            let time = ((axis.coord(point - start) - forward) / offset).clamp(0.0, 1.0);
            (
                time,
                SurfaceHit {
                    point: point + scene.stock_origin,
                    body_id: scene.stock_id,
                    target: None,
                    material: Some(material),
                },
            )
        }))
    }
}

fn rigid_contact_along(
    target: Target<'_>,
    before: Isometry3,
    start: DVec3,
    end: DVec3,
    radius: f64,
) -> Result<Option<(f64, DVec3, Target<'_>)>, WorkpieceError> {
    if before.rotation != target.pose.rotation && target.sphere().is_none() {
        return moving_ball_hit(target, before, start, end, radius);
    }
    Ok(rigid_ball_hit(target, before, start, end, radius))
}

/// For a fixed orientation, the ball's relative trajectory is linear even when the fixture translates.
pub(super) fn rigid_ball_hit(
    target: Target<'_>,
    before: Isometry3,
    start: DVec3,
    end: DVec3,
    radius: f64,
) -> Option<(f64, DVec3, Target<'_>)> {
    let translated = target.pose.translation - before.translation;
    let relative = start + translated;
    let motion = end - relative;
    let speed = motion.length();
    if speed == 0.0 {
        let nearest = target.nearest(relative);
        return (nearest.distance(relative) <= radius + 1e-9).then_some((
            0.0,
            nearest - translated,
            target.at_pose(before),
        ));
    }
    if !target.is_convex() {
        let t = target.mesh_ball_hit(relative, end, radius)?;
        let at = target.at_pose(before.lerp_slerp(&target.pose, t));
        return Some((t, at.nearest(start.lerp(end, t)), at));
    }
    if radius == 0.0 {
        let t = target.closest_along(relative, motion, (0.0, 1.0), 0.0)?;
        return Some((t, start.lerp(end, t), target.at_pose(before.lerp_slerp(&target.pose, t))));
    }
    let mut time = 0.0;
    // Distance to a solid is 1-Lipschitz. Each advance to the current clearance is collision-free.
    for _ in 0..64 {
        let centre = relative + motion * time;
        let nearest = target.nearest(centre);
        let gap = nearest.distance(centre) - radius;
        if gap <= 1e-9 {
            return Some((
                time,
                nearest - translated * (1.0 - time),
                target.at_pose(before.lerp_slerp(&target.pose, time)),
            ));
        }
        time += gap / speed;
        if time > 1.0 {
            return None;
        }
    }
    {
        // Distance to a convex target is convex along this line. Find the minimum even when the
        // probe only touches at a tangent, then bracket the first point at or below its radius.
        let gap = |time: f64| {
            let centre = relative + motion * time;
            centre.distance(target.nearest(centre)) - radius
        };
        let (mut lo, mut hi) = (time.min(1.0), 1.0);
        for _ in 0..48 {
            let third = (hi - lo) / 3.0;
            if gap(lo + third) <= gap(hi - third) {
                hi -= third;
            } else {
                lo += third;
            }
        }
        hi = (hi + lo) * 0.5;
        if gap(hi) > 1e-9 {
            return None;
        }
        lo = time;
        for _ in 0..32 {
            let mid = (lo + hi) * 0.5;
            if gap(mid) <= 1e-9 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let at = target.at_pose(before.lerp_slerp(&target.pose, hi));
        Some((hi, at.nearest(start.lerp(end, hi)), at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::probes::geometry::Primitive;
    use glam::DQuat;

    #[test]
    fn a_grazing_ball_hits_a_sphere_without_endpoint_overlap() {
        let pose = Isometry3::IDENTITY;
        let target = Target::primitive(Primitive::Sphere(0.75), pose);
        let start = DVec3::new(-0.7, 1.0, 0.0);
        let end = DVec3::new(1.3, 1.0, 0.0);
        let (time, _, _) = rigid_ball_hit(target, pose, start, end, 0.25).unwrap();
        assert!((time - 0.35).abs() < 0.0001, "time: {time}");
        let offset = DVec3::Y * 0.001;
        assert!(rigid_ball_hit(target, pose, start + offset, end + offset, 0.25).is_none());
    }

    #[test]
    fn a_ball_sweeps_an_oblique_thin_edit_between_lattice_columns() {
        use bench_types::SimTime;
        use bench_workpiece::journal::ChangeSource;
        use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
        use bench_workpiece::types::{MaterialId, TagId};
        use bench_workpiece::TriDexelWorkpiece;

        let config = WorkpieceConfig::new("stock", DVec3::ZERO, DVec3::splat(2.0), 0.1, InitialShape::Empty);
        let mut stock = TriDexelWorkpiece::create(config, 1).unwrap();
        let min = DVec3::new(0.021, 0.025, 0.035);
        let max = DVec3::new(0.024, 0.028, 0.038);
        let material = MaterialId(1);
        stock
            .apply(&EditOp::AddBox { min, max, material, tag: TagId(0) }, SimTime(0), &ChangeSource::User)
            .unwrap();
        let start = DVec3::new(0.004, 0.020, 0.0355);
        let end = DVec3::new(0.047, 0.038, 0.037);
        let radius = 0.001;
        let solids =
            crate::run::probes::stock_shapes::for_sweep(&stock, DVec3::ZERO, start, end, radius).unwrap();
        assert_eq!(solids.len(), 1);
        let (target, id) = solids[0];
        assert_eq!(id, material);
        let (time, point, _) = rigid_ball_hit(target, target.pose, start, end, radius).unwrap();
        assert!((0.37..0.38).contains(&time), "time: {time}");
        assert!((point.x - min.x).abs() < 1e-9);

        stock.apply(&EditOp::SubtractBox { min, max }, SimTime(1), &ChangeSource::User).unwrap();
        assert!(crate::run::probes::stock_shapes::for_sweep(&stock, DVec3::ZERO, start, end, radius)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_ball_grazes_a_mesh_vertex_between_endpoint_samples() {
        use bench_workpiece::mesh::MeshData;
        use bench_workpiece::triangle_mesh::TriangleMesh;

        let mesh = TriangleMesh::new(&MeshData {
            vertices: vec![[0.0, 0.0, 0.0], [0.001, -0.002, 0.001], [-0.001, -0.002, -0.001]],
            triangles: vec![[0, 1, 2]],
        })
        .unwrap();
        let radius = 0.2;
        let target = Target::mesh(&mesh, Isometry3::IDENTITY);
        let start = DVec3::new(-0.34, radius, 0.0);
        let end = DVec3::new(0.66, radius, 0.0);
        let (time, point, _) = rigid_ball_hit(target, target.pose, start, end, radius).unwrap();
        assert!((time - 0.34).abs() < 0.0001, "time: {time}");
        assert!(point.length() < 1e-9);
        let offset = DVec3::Y * 0.001;
        assert!(rigid_ball_hit(target, target.pose, start + offset, end + offset, radius).is_none());
    }

    #[test]
    fn a_rotating_target_crosses_a_stationary_point_between_samples() {
        let pose = |angle| Isometry3 { translation: DVec3::ZERO, rotation: DQuat::from_rotation_z(angle) };
        let before = pose(-0.8);
        let target = Target::primitive(Primitive::Box(DVec3::new(1.0, 0.01, 0.2)), pose(0.8));
        let point = DVec3::X * 0.99;
        assert!(target.nearest(point).distance(point) > 0.01);
        assert!(target.at_pose(before).nearest(point).distance(point) > 0.01);
        let (time, hit, _) = rigid_contact_along(target, before, point, point, 0.0).unwrap().unwrap();
        assert!((0.49..0.5).contains(&time), "time: {time}");
        assert!(hit.distance(point) < 1e-9);
    }
}
