//! A collision shape in the moving part frame.
use super::asset::CollisionMeshes;
use super::geometry::{intersect, Primitive};
use bench_config::definition::Shape;
use bench_types::Isometry3;
use bench_workpiece::engine::ProbeTarget;
use bench_workpiece::triangle_mesh::TriangleMesh;
use bench_workpiece::types::{Aabb, MaterialId};
use glam::DVec3;

#[derive(Clone, Copy)]
enum Surface<'a> {
    Primitive(Primitive),
    Mesh { mesh: &'a TriangleMesh, scale: f64 },
}

#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    surface: Surface<'a>,
    pub pose: Isometry3,
}

impl<'a> Target<'a> {
    pub(super) fn new(shape: &Shape, pose: Isometry3, meshes: &'a CollisionMeshes) -> Option<Self> {
        let surface = match shape {
            Shape::MeshFile { path, scale } if scale.is_finite() && *scale > 0.0 => {
                Surface::Mesh { mesh: meshes.get(path)?, scale: *scale }
            }
            _ => Surface::Primitive(Primitive::from_shape(shape)?),
        };
        Some(Self { surface, pose })
    }

    pub(super) fn primitive(primitive: Primitive, pose: Isometry3) -> Self {
        Self { surface: Surface::Primitive(primitive), pose }
    }

    pub(super) fn mesh(mesh: &'a TriangleMesh, pose: Isometry3) -> Self {
        Self { surface: Surface::Mesh { mesh, scale: 1.0 }, pose }
    }

    pub(super) fn mesh_ball_hit(self, start: DVec3, end: DVec3, radius: f64) -> Option<f64> {
        let Surface::Mesh { mesh, scale } = self.surface else { return None };
        let inverse = self.pose.inverse();
        let start = inverse.transform_point(start) / scale;
        let end = inverse.transform_point(end) / scale;
        mesh.ball_hit(start, end - start, radius / scale)
    }

    pub(super) fn at_pose(self, pose: Isometry3) -> Self {
        Self { pose, ..self }
    }

    pub(super) fn is_convex(self) -> bool {
        matches!(self.surface, Surface::Primitive(_))
    }

    pub(super) fn nearest(self, point: DVec3) -> DVec3 {
        let local = self.pose.inverse().transform_point(point);
        let nearest = match self.surface {
            Surface::Primitive(shape) => shape.nearest(local),
            Surface::Mesh { mesh, scale } => mesh.nearest(local / scale) * scale,
        };
        self.pose.transform_point(nearest)
    }

    pub(super) fn normal(self, point: DVec3, toward_air: DVec3) -> Option<DVec3> {
        let inverse = self.pose.inverse();
        let local = inverse.transform_point(point);
        let normal = match self.surface {
            Surface::Primitive(shape) => shape.normal(local),
            Surface::Mesh { mesh, scale } => mesh.normal(local / scale, inverse.transform_vector(toward_air)),
        }?;
        Some(self.pose.transform_vector(normal))
    }

    pub(super) fn box_half_extent(self) -> Option<DVec3> {
        let Surface::Primitive(Primitive::Box(half)) = self.surface else { return None };
        Some(half)
    }

    pub(super) fn sphere(self) -> Option<(DVec3, f64)> {
        let Surface::Primitive(Primitive::Sphere(radius)) = self.surface else { return None };
        Some((self.pose.translation, radius))
    }

    pub(super) fn beam_contains_material_ball(
        self,
        origin: DVec3,
        direction: DVec3,
        length: f64,
        radius: f64,
    ) -> bool {
        let mut witness = false;
        let inverse = self.pose.inverse();
        let local = inverse.transform_point(origin);
        let ray = inverse.transform_vector(direction);
        self.for_each_span(local, ray, |span| {
            if let Some((lo, hi)) = intersect(span, (0.0, length)) {
                witness |= [0.25, 0.5, 0.75].into_iter().any(|sample| {
                    let point = local + ray * (lo + (hi - lo) * sample);
                    let inside = match self.surface {
                        Surface::Primitive(primitive) => primitive.interior_radius(point),
                        Surface::Mesh { mesh, scale } => {
                            let point = point / scale;
                            // The open span supplied by the mesh certifies interior parity.
                            point.distance(mesh.nearest_surface(point)) * scale
                        }
                    };
                    inside > radius
                });
            }
        });
        witness
    }

    pub(super) fn closest_along(
        self,
        origin: DVec3,
        direction: DVec3,
        interval: (f64, f64),
        preferred: f64,
    ) -> Option<f64> {
        let inverse = self.pose.inverse();
        let mut nearest: Option<f64> = None;
        self.for_each_span(inverse.transform_point(origin), inverse.transform_vector(direction), |span| {
            if let Some((lo, hi)) = intersect(span, interval) {
                let value = preferred.clamp(lo, hi);
                if nearest.is_none_or(|old| (value - preferred).abs() < (old - preferred).abs()) {
                    nearest = Some(value);
                }
            }
        });
        nearest
    }

    fn for_each_span(self, origin: DVec3, direction: DVec3, mut visit: impl FnMut((f64, f64))) {
        match self.surface {
            Surface::Primitive(shape) => {
                if let Some(span) = shape.span(origin, direction) {
                    visit(span);
                }
            }
            Surface::Mesh { mesh, scale } => mesh.for_each_span(origin / scale, direction / scale, visit),
        }
    }

    fn local_bounds(self) -> (DVec3, DVec3) {
        match self.surface {
            Surface::Primitive(shape) => (-shape.half_extent(), shape.half_extent()),
            Surface::Mesh { mesh, scale } => {
                let (lo, hi) = mesh.bounds();
                (lo * scale, hi * scale)
            }
        }
    }

    pub(super) fn bounds(self) -> (DVec3, DVec3) {
        let (lo, hi) = self.local_bounds();
        let centre = self.pose.transform_point((lo + hi) * 0.5);
        let half = (hi - lo) * 0.5;
        let extent = self.pose.transform_vector(DVec3::X).abs() * half.x
            + self.pose.transform_vector(DVec3::Y).abs() * half.y
            + self.pose.transform_vector(DVec3::Z).abs() * half.z;
        (centre - extent, centre + extent)
    }

    pub(super) fn motion_bound(self, previous: Isometry3) -> f64 {
        let (lo, hi) = self.local_bounds();
        let reach = lo.abs().max(hi.abs()).length();
        self.pose.translation.distance(previous.translation)
            + reach * previous.rotation.angle_between(self.pose.rotation)
    }
}

impl ProbeTarget for Target<'_> {
    fn bounds(&self) -> Aabb {
        let (min, max) = Target::bounds(*self);
        Aabb { min, max }
    }

    fn may_contain(&self, centre: DVec3, half_diagonal: f64) -> bool {
        self.nearest(centre).distance(centre) <= half_diagonal
    }

    fn at_point(&self, point: DVec3, roundoff_mm: f64) -> Option<MaterialId> {
        // The fixture filter has already accepted its conductivity. Rigid contacts
        // do not assign a stock material id to the public measurement.
        (self.nearest(point).distance(point) <= roundoff_mm).then_some(MaterialId(0))
    }

    fn surfaces_near(&self, point: DVec3, visit: &mut dyn FnMut(DVec3)) {
        visit(self.nearest(point));
    }
}
