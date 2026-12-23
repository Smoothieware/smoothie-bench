//! Probe volumes and material tests in part coordinates.
use super::asset::CollisionMeshes;
use super::geometry::{intersect, Primitive};
use super::target::Target;
use bench_config::definition::{ProbeDefinition, ProbeKind, ProbeTip};
use bench_machine::machine::Machine;
use bench_machine::tree::transform_to_isometry;
use bench_types::Isometry3;
use bench_workpiece::engine::{ProbeShape, TranslatedProbe};
use bench_workpiece::error::WorkpieceError;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::types::{Axis, MaterialId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

pub(super) const CONTACT_TOLERANCE_MM: f64 = 0.001;

#[derive(Clone, Copy, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct SamplePose {
    pub centre: DVec3,
    pub direction: DVec3,
    // For tool setters, the moving point is the active tool. The sensor attachment is the target.
    pub setter: Option<Isometry3>,
}

impl SamplePose {
    pub(super) fn interpolate(self, next: Self, fraction: f64) -> Self {
        let rotation = DQuat::from_rotation_arc(self.direction, next.direction);
        Self {
            centre: self.centre.lerp(next.centre, fraction),
            direction: DQuat::IDENTITY.slerp(rotation, fraction) * self.direction,
            setter: self.setter.zip(next.setter).map(|(from, to)| from.lerp_slerp(&to, fraction)),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Volume {
    Ball(f64),
    Cylinder { radius: f64, half_height: f64 },
    Ray(f64),
}

impl Volume {
    fn from_tip(tip: ProbeTip) -> Option<Self> {
        match tip {
            ProbeTip::Point => Some(Self::Ball(0.0)),
            ProbeTip::Sphere { radius } if radius.is_finite() && radius > 0.0 => Some(Self::Ball(radius)),
            ProbeTip::Cylinder { radius, height }
                if radius.is_finite() && radius > 0.0 && height.is_finite() && height > 0.0 =>
            {
                Some(Self::Cylinder { radius, half_height: height * 0.5 })
            }
            _ => None,
        }
    }

    pub(super) fn translated(
        self,
        start: SamplePose,
        end: SamplePose,
        margin: f64,
    ) -> Option<TranslatedProbe> {
        if start.direction != end.direction {
            return None;
        }
        let shape = match self {
            Self::Ball(_) => return None,
            Self::Ray(length) => ProbeShape::Beam { length: length + margin },
            Self::Cylinder { radius, half_height } => {
                ProbeShape::Cylinder { radius: radius + margin, half_height: half_height + margin }
            }
        };
        Some(TranslatedProbe { start: start.centre, end: end.centre, axis: start.direction, shape })
    }

    fn extent(self) -> f64 {
        match self {
            Self::Ball(radius) | Self::Ray(radius) => radius,
            Self::Cylinder { radius, half_height } => radius.hypot(half_height),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct SensorGeometry {
    pub(super) volume: Volume,
    pub setter: bool,
    pub conductive: bool,
}

impl SensorGeometry {
    pub(super) fn new(probe: &ProbeDefinition) -> Option<Self> {
        let volume = match probe.kind {
            ProbeKind::Optical { threshold_mm } | ProbeKind::Inductive { threshold_mm } => {
                if !threshold_mm.is_finite() || threshold_mm < 0.0 {
                    return None;
                }
                Volume::Ray(threshold_mm)
            }
            _ => Volume::from_tip(probe.tip)?,
        };
        Some(Self {
            volume,
            setter: probe.kind == ProbeKind::ToolSetter,
            conductive: matches!(probe.kind, ProbeKind::Conductive | ProbeKind::Inductive { .. }),
        })
    }

    pub(super) fn extent(self) -> f64 {
        self.volume.extent()
    }

    pub(super) fn with_margin(self, margin: f64) -> Self {
        let volume = match self.volume {
            Volume::Ball(radius) => Volume::Ball(radius + margin),
            Volume::Cylinder { radius, half_height } => {
                Volume::Cylinder { radius: radius + margin, half_height: half_height + margin }
            }
            Volume::Ray(length) => Volume::Ray(length + margin),
        };
        Self { volume, ..self }
    }

    fn at(self, pose: SamplePose, margin: f64) -> ProbeVolume {
        let SamplePose { centre, direction, .. } = pose;
        match self.volume {
            Volume::Ball(radius) => ProbeVolume::Ball { centre, radius: radius + margin },
            Volume::Cylinder { radius, half_height } => ProbeVolume::Cylinder(TranslatedProbe {
                start: centre,
                end: centre,
                axis: direction,
                shape: ProbeShape::Cylinder { radius: radius + margin, half_height: half_height + margin },
            }),
            Volume::Ray(length) => ProbeVolume::Ray { origin: centre, direction, length: length + margin },
        }
    }

    pub(super) fn rigid_contact(
        self,
        pose: SamplePose,
        target: Target<'_>,
    ) -> Result<Option<DVec3>, WorkpieceError> {
        self.at(pose, 0.0).rigid_hit(target)
    }

    pub(super) fn setter_target(self, pose: SamplePose) -> Option<Target<'static>> {
        let primitive = match self.volume {
            Volume::Ball(radius) => Primitive::Sphere(radius),
            Volume::Cylinder { radius, half_height } => Primitive::Cylinder { radius, half_height },
            Volume::Ray(_) => return None,
        };
        Some(Target::primitive(primitive, pose.setter?))
    }

    fn setter_hit(self, pose: SamplePose, margin: f64) -> Option<DVec3> {
        let shape = self.setter_target(pose)?;
        let nearest = shape.nearest(pose.centre);
        (nearest.distance(pose.centre) <= margin + 1e-9).then_some(nearest)
    }
}

enum ProbeVolume {
    Ball { centre: DVec3, radius: f64 },
    Cylinder(TranslatedProbe),
    Ray { origin: DVec3, direction: DVec3, length: f64 },
}

impl ProbeVolume {
    fn stock_hit(
        self,
        stock: &TriDexelWorkpiece,
        accepts: impl Fn(MaterialId) -> bool,
    ) -> Result<Option<(DVec3, MaterialId)>, WorkpieceError> {
        match self {
            Self::Ball { centre, radius } => {
                if radius == 0.0 {
                    return Ok(stock
                        .first_material_along(centre, DVec3::X, 0.0, accepts)?
                        .map(|(_, material)| (centre, material)));
                }
                Ok(stock
                    .sweep_ball(centre, centre, radius, CONTACT_TOLERANCE_MM, accepts)?
                    .map(|(_, hit)| (hit.point_mm, hit.material)))
            }
            Self::Ray { origin, direction, length } => {
                directional_stock_hit(stock, origin, direction, length, accepts)
            }
            Self::Cylinder(tip) => Ok(stock
                .sweep_translated_probe(tip, CONTACT_TOLERANCE_MM, accepts)?
                .map(|hit| (hit.point, hit.material))),
        }
    }

    fn rigid_hit(&self, target: Target<'_>) -> Result<Option<DVec3>, WorkpieceError> {
        Ok(match *self {
            Self::Ball { centre, radius } => {
                let nearest = target.nearest(centre);
                (nearest.distance(centre) <= radius + 1e-9).then_some(nearest)
            }
            Self::Ray { origin, direction, length } => target
                .closest_along(origin, direction, (0.0, length), 0.0)
                .map(|start| origin + direction * start),
            Self::Cylinder(tip) => tip.first_contact(&target, CONTACT_TOLERANCE_MM)?.map(|hit| hit.point),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Obstacle<'a> {
    pub id: &'a str,
    pub link: &'a str,
    pub shape: Target<'a>,
    pub conductive: bool,
}

pub(super) fn obstacles<'a>(machine: &'a Machine, meshes: &'a CollisionMeshes) -> Vec<Obstacle<'a>> {
    let mut shapes = Vec::new();
    // A tool setter is a solid too: a touch probe in the spindle closes its own switch against it.
    for probe in &machine.definition().probes {
        let ProbeTip::Sphere { radius } = probe.tip else { continue };
        if probe.kind != ProbeKind::ToolSetter {
            continue;
        }
        let Some(placement) = machine.probe_in_part(&probe.probe_id) else { continue };
        shapes.push(Obstacle {
            id: &probe.probe_id,
            link: placement.link,
            shape: Target::primitive(Primitive::Sphere(radius), placement.pose),
            conductive: true,
        });
    }
    for holder in &machine.definition().workholding {
        let Some(pose) = machine.link_in_part(holder.attached_to.as_str()) else { continue };
        if let Some(shape) = Target::new(&holder.footprint, pose, meshes) {
            shapes.push(Obstacle {
                id: &holder.workholding_id,
                link: holder.attached_to.as_str(),
                shape,
                conductive: holder.conductive,
            });
        }
    }
    for link in &machine.definition().tree.links {
        if let Some(pose) = machine.link_in_part(link.link_id.as_str()) {
            for collision in &link.collision {
                let pose = pose.compose(&transform_to_isometry(&collision.offset));
                if let Some(shape) = Target::new(&collision.shape, pose, meshes) {
                    shapes.push(Obstacle {
                        id: link.link_id.as_str(),
                        link: link.link_id.as_str(),
                        shape,
                        conductive: collision.conductive,
                    });
                }
            }
        }
    }
    shapes
}

#[derive(Clone, Copy)]
pub(super) struct SurfaceHit<'a> {
    pub point: DVec3,
    pub body_id: Option<&'a str>,
    pub target: Option<Target<'a>>,
    pub material: Option<MaterialId>,
}

#[derive(Clone, Copy)]
pub(super) struct Scene<'a, 'poses> {
    pub stock: Option<&'a TriDexelWorkpiece>,
    pub stock_origin: DVec3,
    pub stock_id: Option<&'a str>,
    pub stock_mesh: Option<(Target<'a>, MaterialId)>,
    pub obstacles: &'poses [Obstacle<'a>],
    pub materials: &'a MaterialTable,
}

impl<'a> Scene<'a, '_> {
    /// Recover contact detail once, at the selected hit, rather than during every bracket query.
    pub(super) fn describe(
        &self,
        sensor: SensorGeometry,
        hit: SurfaceHit<'_>,
        toward_air: DVec3,
    ) -> (Option<DVec3>, Option<String>) {
        let material = hit
            .material
            .and_then(|material| self.materials.get(material))
            .map(|material| material.name.clone());
        if let Some(target) = hit.target {
            return (target.normal(hit.point, toward_air), material);
        }
        let Some(stock) = self.stock else { return (None, None) };
        let local = hit.point - self.stock_origin;
        let accepts = |id| !sensor.conductive || self.materials.get(id).is_some_and(|m| m.conductive);
        let normal = toward_air.try_normalize().and_then(|out| {
            let distance = stock.dims().pitch * 2.0;
            stock
                .ray_cast_exact_filtered(local + out * distance, -out, distance * 2.0, |material| {
                    accepts(MaterialId(material))
                })
                .ok()
                .flatten()
                .filter(|hit| !hit.inside && hit.point.distance(local) < distance)
                .map(|hit| hit.normal)
        });
        (normal, material)
    }

    pub(super) fn clearance(&self, sensor: SensorGeometry, pose: SamplePose, carrier: &str) -> Option<f64> {
        let centre = pose.centre;
        if sensor.setter {
            return pose
                .setter
                .map(|setter| (setter.translation.distance(centre) - sensor.extent()).max(0.0));
        }
        let stock = self.stock.map(|stock| {
            let dims = stock.dims();
            let min = dims.origin + self.stock_origin;
            centre.distance(centre.clamp(min, min + dims.extent))
        });
        let rigid = self
            .obstacles
            .iter()
            .filter(|shape| shape.link != carrier && (!sensor.conductive || shape.conductive))
            .map(|shape| centre.distance(shape.shape.nearest(centre)));
        stock.into_iter().chain(rigid).reduce(f64::min).map(|distance| (distance - sensor.extent()).max(0.0))
    }

    /// Find a witness that survives a displacement bound on the entire interval.
    #[allow(clippy::too_many_arguments)] // independent geometric inputs
    pub(super) fn covers_release_interval(
        &self,
        sensor: SensorGeometry,
        pose: SamplePose,
        carrier: &str,
        margin: f64,
        previous: &[Isometry3],
        fraction: f64,
        travel: f64,
    ) -> Result<bool, WorkpieceError> {
        let reserve = travel + 2e-9;
        let smaller = margin - reserve;
        if sensor.setter {
            return Ok(smaller >= 0.0 && sensor.setter_hit(pose, smaller).is_some());
        }
        match sensor.volume {
            Volume::Ball(radius) if radius + smaller >= 0.0 => {
                return Ok(self.hit(sensor, pose, carrier, smaller, previous, fraction)?.is_some());
            }
            Volume::Cylinder { radius, half_height } if radius.min(half_height) + smaller > 0.0 => {
                return Ok(self.hit(sensor, pose, carrier, smaller, previous, fraction)?.is_some());
            }
            Volume::Ray(length) => {
                let length = length + margin;
                if let Some(stock) = self.stock {
                    if stock.line_has_material_ball(
                        pose.centre - self.stock_origin,
                        pose.direction,
                        length,
                        reserve,
                        |id| !sensor.conductive || self.materials.get(id).is_some_and(|m| m.conductive),
                    )? {
                        return Ok(true);
                    }
                }
                return Ok(self.obstacles.iter().enumerate().any(|(index, body)| {
                    let target = obstacle_at(body.shape, previous.get(index), fraction);
                    body.link != carrier
                        && (!sensor.conductive || body.conductive)
                        && target.beam_contains_material_ball(pose.centre, pose.direction, length, reserve)
                }));
            }
            _ => {}
        }
        Ok(false)
    }

    pub(super) fn hit(
        &self,
        sensor: SensorGeometry,
        pose: SamplePose,
        carrier: &str,
        margin: f64,
        previous: &[Isometry3],
        fraction: f64,
    ) -> Result<Option<SurfaceHit<'a>>, WorkpieceError> {
        if sensor.setter {
            return Ok(sensor.setter_hit(pose, margin).map(|point| SurfaceHit {
                point,
                body_id: None,
                target: sensor.setter_target(pose),
                material: None,
            }));
        }
        let stock = self.stock_hit(sensor, pose, margin)?;
        let rigid = self.rigid_hit(sensor, pose, carrier, margin, previous, fraction)?;
        Ok(match (stock, rigid) {
            (Some(stock), Some(rigid))
                if stock.point.distance_squared(pose.centre) <= rigid.point.distance_squared(pose.centre) =>
            {
                Some(stock)
            }
            (stock, rigid) => rigid.or(stock),
        })
    }

    pub(super) fn rigid_hit(
        &self,
        sensor: SensorGeometry,
        pose: SamplePose,
        carrier: &str,
        margin: f64,
        previous: &[Isometry3],
        fraction: f64,
    ) -> Result<Option<SurfaceHit<'a>>, WorkpieceError> {
        let mut hit: Option<SurfaceHit<'_>> = None;
        let volume = sensor.at(pose, margin);
        for (index, obstacle) in self.obstacles.iter().enumerate() {
            if obstacle.link == carrier || (sensor.conductive && !obstacle.conductive) {
                continue;
            }
            let shape = obstacle_at(obstacle.shape, previous.get(index), fraction);
            if let Some(point) = volume.rigid_hit(shape)? {
                if hit.is_none_or(|hit| {
                    point.distance_squared(pose.centre) < hit.point.distance_squared(pose.centre)
                }) {
                    hit = Some(SurfaceHit {
                        point,
                        body_id: Some(obstacle.id),
                        target: Some(shape),
                        material: None,
                    });
                }
            }
        }
        Ok(hit)
    }

    pub(super) fn stock_hit(
        &self,
        sensor: SensorGeometry,
        pose: SamplePose,
        margin: f64,
    ) -> Result<Option<SurfaceHit<'a>>, WorkpieceError> {
        let Some(stock) = self.stock else { return Ok(None) };
        let accepts = |id| !sensor.conductive || self.materials.get(id).is_some_and(|m| m.conductive);
        if let Volume::Ball(radius) = sensor.volume {
            let radius = radius + margin;
            if let Some((target, material)) = self.stock_mesh {
                let point = target.nearest(pose.centre);
                return Ok((accepts(material) && point.distance(pose.centre) <= radius + 1e-9).then_some(
                    SurfaceHit {
                        point,
                        body_id: self.stock_id,
                        target: Some(target),
                        material: Some(material),
                    },
                ));
            }
            if let Some(solids) =
                super::stock_shapes::for_sweep(stock, self.stock_origin, pose.centre, pose.centre, radius)
            {
                return Ok(solids
                    .into_iter()
                    .filter(|(_, material)| accepts(*material))
                    .filter_map(|(target, material)| {
                        let point = target.nearest(pose.centre);
                        let distance = point.distance(pose.centre);
                        (distance <= radius + 1e-9).then_some((
                            distance,
                            SurfaceHit {
                                point,
                                body_id: self.stock_id,
                                target: Some(target),
                                material: Some(material),
                            },
                        ))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, hit)| hit));
            }
        }
        // A point switch withdrawing from a machined floor still overlaps while
        // material lies inside its release margin. A ray along the stylus gives
        // an exact witness even at the boundary between adjacent cutter passes.
        // A miss cannot exclude a side contact, so retain the full volume query.
        if matches!(sensor.volume, Volume::Ball(0.0)) && margin > 0.0 {
            let local = pose.centre - self.stock_origin;
            if let Some((distance, material)) =
                stock.first_material_along(local, pose.direction, margin, accepts)?
            {
                return Ok(Some(SurfaceHit {
                    point: pose.centre + pose.direction * distance,
                    body_id: self.stock_id,
                    target: None,
                    material: Some(material),
                }));
            }
        }
        let origin = SamplePose { centre: pose.centre - self.stock_origin, ..pose };
        Ok(sensor.at(origin, margin).stock_hit(stock, accepts)?.map(|(point, material)| SurfaceHit {
            point: point + self.stock_origin,
            body_id: self.stock_id,
            target: None,
            material: Some(material),
        }))
    }
}

pub(super) fn obstacle_at<'a>(target: Target<'a>, before: Option<&Isometry3>, fraction: f64) -> Target<'a> {
    before.map_or(target, |from| target.at_pose(from.lerp_slerp(&target.pose, fraction)))
}

/// Directional probes evaluate the actual beam against the stock edit history.
fn directional_stock_hit(
    stock: &TriDexelWorkpiece,
    origin: DVec3,
    direction: DVec3,
    length: f64,
    accepts: impl Fn(MaterialId) -> bool,
) -> Result<Option<(DVec3, MaterialId)>, WorkpieceError> {
    Ok(stock
        .first_material_along(origin, direction, length, accepts)?
        .map(|(distance, material)| (origin + direction * distance, material)))
}

pub(super) fn stock_span(
    stock: &TriDexelWorkpiece,
    axis: Axis,
    line: DVec3,
    span: (f64, f64),
    preferred: f64,
    accepts: impl Fn(MaterialId) -> bool,
) -> Result<Option<(DVec3, MaterialId)>, WorkpieceError> {
    let dims = stock.dims();
    let rel = axis.coord(line) - dims.origin_along(axis);
    let Some((lo, hi)) = intersect(span, (-rel, dims.extent_along(axis) - rel)) else { return Ok(None) };
    let (u, v) = axis.plane_axes();
    let mut nearest: Option<(f64, MaterialId)> = None;
    for w in dims.layer_of(axis, rel + lo)..=dims.layer_of(axis, rel + hi) {
        for interval in stock.evaluate_ray_at_position(axis, (u.coord(line), v.coord(line)), w, u64::MAX)? {
            let material = MaterialId(interval.material);
            if !accepts(material) {
                continue;
            }
            if let Some((a, b)) =
                intersect((lo, hi), (f64::from(interval.lo) - rel, f64::from(interval.hi) - rel))
            {
                let t = preferred.clamp(a, b);
                if nearest.is_none_or(|(old, _)| (t - preferred).abs() < (old - preferred).abs()) {
                    nearest = Some((t, material));
                }
            }
        }
    }
    Ok(nearest.map(|(t, material)| (line + axis.unit() * t, material)))
}
