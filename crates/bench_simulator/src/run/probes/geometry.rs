//! Exact ray spans and nearest points for the rigid primitives used by probes.
use bench_config::definition::{triangle_vertices, Shape};
#[cfg(test)]
use bench_types::Isometry3;
#[cfg(test)]
use glam::DQuat;
use glam::DVec3;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Primitive {
    Box(DVec3),
    Sphere(f64),
    Cylinder { radius: f64, half_height: f64 },
    Capsule { radius: f64, half_height: f64 },
    TrianglePrism { side: f64, half_height: f64 },
}

impl Primitive {
    pub(super) fn from_shape(shape: &Shape) -> Option<Self> {
        let primitive = match *shape {
            Shape::Box { size } => Self::Box(DVec3::from_array(size) * 0.5),
            Shape::Sphere { radius } => Self::Sphere(radius),
            Shape::Cylinder { radius, height } => Self::Cylinder { radius, half_height: height * 0.5 },
            Shape::Capsule { radius, height } => Self::Capsule { radius, half_height: height * 0.5 },
            Shape::TrianglePrism { side, height } => Self::TrianglePrism { side, half_height: height * 0.5 },
            Shape::MeshFile { .. } => return None,
        };
        let half = primitive.half_extent();
        (half.is_finite() && half.min_element() > 0.0).then_some(primitive)
    }

    pub(super) fn half_extent(self) -> DVec3 {
        match self {
            Self::Box(half) => half,
            Self::Sphere(radius) => DVec3::splat(radius),
            Self::Cylinder { radius, half_height } => DVec3::new(radius, radius, half_height),
            Self::Capsule { radius, half_height } => DVec3::new(radius, radius, half_height + radius),
            Self::TrianglePrism { side, half_height } => {
                DVec3::new(side * 0.5, side / 3.0_f64.sqrt(), half_height)
            }
        }
    }

    pub(super) fn nearest(self, point: DVec3) -> DVec3 {
        match self {
            Self::Box(half) => point.clamp(-half, half),
            Self::Sphere(radius) => within_ball(point, radius),
            Self::Cylinder { radius, half_height } => {
                let radial = within_ball(DVec3::new(point.x, point.y, 0.0), radius);
                DVec3::new(radial.x, radial.y, point.z.clamp(-half_height, half_height))
            }
            Self::Capsule { radius, half_height } => {
                let axis = DVec3::Z * point.z.clamp(-half_height, half_height);
                axis + within_ball(point - axis, radius)
            }
            Self::TrianglePrism { side, half_height } => {
                let z = point.z.clamp(-half_height, half_height);
                let point = DVec3::new(point.x, point.y, z);
                if prism_sides().iter().all(|normal| normal.dot(point) <= side / 12.0_f64.sqrt()) {
                    return point;
                }
                let vertices = triangle_vertices(side).map(|[x, y]| DVec3::new(x, y, z));
                [(0, 1), (1, 2), (2, 0)]
                    .map(|(i, j)| {
                        let a = vertices[i];
                        let delta = vertices[j] - a;
                        a + delta * ((point - a).dot(delta) / delta.length_squared()).clamp(0.0, 1.0)
                    })
                    .into_iter()
                    .min_by(|a, b| a.distance_squared(point).total_cmp(&b.distance_squared(point)))
                    .unwrap_or(point)
            }
        }
    }

    /// Radius of an inscribed ball centered at this point (negative in air).
    pub(super) fn interior_radius(self, point: DVec3) -> f64 {
        match self {
            Self::Box(half) => (half - point.abs()).min_element(),
            Self::Sphere(radius) => radius - point.length(),
            Self::Cylinder { radius, half_height } => {
                (radius - point.x.hypot(point.y)).min(half_height - point.z.abs())
            }
            Self::Capsule { radius, half_height } => {
                radius - (point - DVec3::Z * point.z.clamp(-half_height, half_height)).length()
            }
            Self::TrianglePrism { side, half_height } => prism_planes(side, half_height)
                .into_iter()
                .map(|(normal, limit)| limit - normal.dot(point))
                .fold(f64::INFINITY, f64::min),
        }
    }

    pub(super) fn normal(self, point: DVec3) -> Option<DVec3> {
        let direction = match self {
            Self::Box(half) => {
                let distance = half - point.abs();
                let axis = (0..3).min_by(|&a, &b| distance[a].total_cmp(&distance[b]))?;
                [DVec3::X, DVec3::Y, DVec3::Z][axis] * point[axis].signum()
            }
            Self::Sphere(_) => point,
            Self::Cylinder { radius, half_height } => {
                let radial = DVec3::new(point.x, point.y, 0.0);
                if half_height - point.z.abs() < radius - radial.length() {
                    DVec3::Z * point.z.signum()
                } else {
                    radial
                }
            }
            Self::Capsule { half_height, .. } => point - DVec3::Z * point.z.clamp(-half_height, half_height),
            Self::TrianglePrism { side, half_height } => {
                prism_planes(side, half_height)
                    .into_iter()
                    .min_by(|(a, lo), (b, hi)| (lo - a.dot(point)).total_cmp(&(hi - b.dot(point))))?
                    .0
            }
        };
        direction.try_normalize()
    }

    pub(super) fn span(self, origin: DVec3, direction: DVec3) -> Option<(f64, f64)> {
        match self {
            Self::Box(half) => {
                let xy =
                    intersect(slab(origin.x, direction.x, half.x)?, slab(origin.y, direction.y, half.y)?)?;
                intersect(xy, slab(origin.z, direction.z, half.z)?)
            }
            Self::Sphere(radius) => circle(origin, direction, radius),
            Self::Cylinder { radius, half_height } => cylinder(origin, direction, radius, half_height),
            Self::Capsule { radius, half_height } => {
                // The union of the cylinder and both spherical ends is convex, so their ray spans have no gap.
                [
                    cylinder(origin, direction, radius, half_height),
                    circle(origin - DVec3::Z * half_height, direction, radius),
                    circle(origin + DVec3::Z * half_height, direction, radius),
                ]
                .into_iter()
                .flatten()
                .reduce(|(lo, hi), (a, b)| (lo.min(a), hi.max(b)))
            }
            Self::TrianglePrism { side, half_height } => prism_planes(side, half_height)
                .into_iter()
                .try_fold((f64::NEG_INFINITY, f64::INFINITY), |span, (normal, limit)| {
                    let distance = limit - normal.dot(origin);
                    let heading = normal.dot(direction);
                    if heading == 0.0 {
                        return (distance >= 0.0).then_some(span);
                    }
                    let t = distance / heading;
                    if heading > 0.0 {
                        intersect(span, (f64::NEG_INFINITY, t))
                    } else {
                        intersect(span, (t, f64::INFINITY))
                    }
                }),
        }
    }
}

fn prism_sides() -> [DVec3; 3] {
    let nx = 3.0_f64.sqrt() * 0.5;
    [-DVec3::Y, DVec3::new(nx, 0.5, 0.0), DVec3::new(-nx, 0.5, 0.0)]
}

fn prism_planes(side: f64, half_height: f64) -> [(DVec3, f64); 5] {
    let [a, b, c] = prism_sides().map(|normal| (normal, side / 12.0_f64.sqrt()));
    [a, b, c, (DVec3::Z, half_height), (-DVec3::Z, half_height)]
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RigidShape {
    pub primitive: Primitive,
    pub pose: Isometry3,
}

#[cfg(test)]
impl RigidShape {
    pub(super) fn cylinder(centre: DVec3, direction: DVec3, radius: f64, half_height: f64) -> Self {
        let pose = Isometry3 { translation: centre, rotation: DQuat::from_rotation_arc(DVec3::Z, direction) };
        Self { primitive: Primitive::Cylinder { radius, half_height }, pose }
    }

    #[cfg(test)]
    pub(super) fn nearest(self, point: DVec3) -> DVec3 {
        self.pose.transform_point(self.primitive.nearest(self.pose.inverse().transform_point(point)))
    }

    pub(super) fn span(self, origin: DVec3, direction: DVec3) -> Option<(f64, f64)> {
        let inverse = self.pose.inverse();
        self.primitive.span(inverse.transform_point(origin), inverse.transform_vector(direction))
    }
}

fn within_ball(point: DVec3, radius: f64) -> DVec3 {
    if point.length_squared() <= radius * radius {
        point
    } else {
        point.normalize() * radius
    }
}

pub(super) fn intersect((lo, hi): (f64, f64), (a, b): (f64, f64)) -> Option<(f64, f64)> {
    let overlap = (lo.max(a), hi.min(b));
    (overlap.0 <= overlap.1).then_some(overlap)
}

fn slab(origin: f64, direction: f64, half: f64) -> Option<(f64, f64)> {
    if direction == 0.0 {
        return (origin.abs() <= half).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let a = (-half - origin) / direction;
    let b = (half - origin) / direction;
    Some((a.min(b), a.max(b)))
}

fn circle(origin: DVec3, direction: DVec3, radius: f64) -> Option<(f64, f64)> {
    let speed_squared = direction.length_squared();
    if speed_squared == 0.0 {
        return (origin.length_squared() <= radius * radius).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let midpoint = -origin.dot(direction) / speed_squared;
    let closest = origin + midpoint * direction;
    let remaining = radius * radius - closest.length_squared();
    if remaining < 0.0 {
        return None;
    }
    let span = (remaining / speed_squared).sqrt();
    Some((midpoint - span, midpoint + span))
}

fn cylinder(origin: DVec3, direction: DVec3, radius: f64, half: f64) -> Option<(f64, f64)> {
    intersect(
        circle(DVec3::new(origin.x, origin.y, 0.0), DVec3::new(direction.x, direction.y, 0.0), radius)?,
        slab(origin.z, direction.z, half)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::float_cmp)] // exact values
    #[test]
    fn triangular_prism_only_occupies_its_three_sided_outline() {
        let prism = Primitive::TrianglePrism { side: 12.0, half_height: 2.0 };
        let origin = DVec3::new(0.0, 0.0, 10.0);
        assert_eq!(prism.span(origin, -DVec3::Z), Some((8.0, 12.0)));
        assert!(prism.span(origin + DVec3::new(5.0, 5.0, 0.0), -DVec3::Z).is_none());
        let underside = DVec3::new(0.0, 0.0, -3.0);
        assert_eq!(prism.nearest(underside), DVec3::new(0.0, 0.0, -2.0));
        assert_eq!(prism.normal(underside), Some(-DVec3::Z));
        assert_eq!(prism.interior_radius(underside), -1.0);
    }

    #[test]
    fn tilted_cylinder_ray_and_nearest_point_agree() {
        let target = RigidShape::cylinder(DVec3::ZERO, DVec3::X, 1.0, 2.0);
        let point = DVec3::new(3.0, 0.5, 0.0);
        let (near, far) = target.span(point, -DVec3::X).unwrap();
        assert!((near - 1.0).abs() < 1e-12 && (far - 5.0).abs() < 1e-12);
        assert!(target.nearest(point).distance(point - DVec3::X) < 1e-12);
        assert!(target.span(DVec3::new(3.0, 1.1, 0.0), -DVec3::X).is_none());
    }
}
