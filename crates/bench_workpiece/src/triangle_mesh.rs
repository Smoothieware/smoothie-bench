//! Local-space distances and ray intervals for a collision mesh.
use crate::mesh::MeshData;
use glam::DVec3;

pub(crate) type Triangle = [DVec3; 3];

#[derive(Clone, Copy)]
struct Bounds {
    min: DVec3,
    max: DVec3,
}

impl Bounds {
    fn of(triangles: &[Triangle]) -> Self {
        triangles.iter().flatten().fold(
            Self { min: DVec3::splat(f64::INFINITY), max: DVec3::splat(f64::NEG_INFINITY) },
            |bounds, &point| Self { min: bounds.min.min(point), max: bounds.max.max(point) },
        )
    }

    fn ray(self, origin: DVec3, direction: DVec3) -> Option<(f64, f64)> {
        let mut lo = f64::NEG_INFINITY;
        let mut hi = f64::INFINITY;
        for i in 0..3 {
            if direction[i] == 0.0 {
                if origin[i] < self.min[i] || origin[i] > self.max[i] {
                    return None;
                }
            } else {
                let a = (self.min[i] - origin[i]) / direction[i];
                let b = (self.max[i] - origin[i]) / direction[i];
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
        }
        (lo <= hi).then_some((lo, hi))
    }

    fn distance_squared(self, point: DVec3) -> f64 {
        point.distance_squared(point.clamp(self.min, self.max))
    }
}

struct Node {
    bounds: Bounds,
    children: Option<Box<[Node; 2]>>,
    first: usize,
    end: usize,
}

impl Node {
    fn build(triangles: &mut [Triangle], first: usize) -> Self {
        let bounds = Bounds::of(triangles);
        let end = first + triangles.len();
        let children = if triangles.len() <= 8 {
            None
        } else {
            let extent = bounds.max - bounds.min;
            let axis = (0..3).max_by(|&a, &b| extent[a].total_cmp(&extent[b])).unwrap_or(0);
            let middle = triangles.len() / 2;
            triangles.select_nth_unstable_by(middle, |a, b| {
                let projection = |triangle: &Triangle| triangle.iter().map(|point| point[axis]).sum::<f64>();
                projection(a).total_cmp(&projection(b))
            });
            let (left, right) = triangles.split_at_mut(middle);
            Some(Box::new([Self::build(left, first), Self::build(right, first + middle)]))
        };
        Self { bounds, children, first, end }
    }

    fn nearest(&self, triangles: &[Triangle], point: DVec3, best: &mut (DVec3, f64, DVec3)) {
        if self.bounds.distance_squared(point) > best.1 {
            return;
        }
        if let Some(children) = &self.children {
            let [a, b] = children.as_ref();
            let (first, second) = if a.bounds.distance_squared(point) <= b.bounds.distance_squared(point) {
                (a, b)
            } else {
                (b, a)
            };
            first.nearest(triangles, point, best);
            second.nearest(triangles, point, best);
        } else {
            for &triangle in &triangles[self.first..self.end] {
                let candidate = closest_on_triangle(point, triangle);
                let squared = candidate.distance_squared(point);
                if squared < best.1 {
                    let [a, b, c] = triangle;
                    *best = (candidate, squared, (b - a).cross(c - a).normalize());
                }
            }
        }
    }

    fn facets_near(
        &self,
        triangles: &[Triangle],
        point: DVec3,
        radius_squared: f64,
        visit: &mut impl FnMut(Triangle, f64),
    ) {
        if self.bounds.distance_squared(point) > radius_squared {
            return;
        }
        if let Some(children) = &self.children {
            for child in children.as_ref() {
                child.facets_near(triangles, point, radius_squared, visit);
            }
        } else {
            for &triangle in &triangles[self.first..self.end] {
                let distance = closest_on_triangle(point, triangle).distance_squared(point);
                if distance <= radius_squared {
                    visit(triangle, distance);
                }
            }
        }
    }

    fn crossings(&self, triangles: &[Triangle], origin: DVec3, direction: DVec3, hits: &mut Vec<f64>) {
        if self.bounds.ray(origin, direction).is_none() {
            return;
        }
        if let Some(children) = &self.children {
            for child in children.as_ref() {
                child.crossings(triangles, origin, direction, hits);
            }
        } else {
            hits.extend(
                triangles[self.first..self.end]
                    .iter()
                    .filter_map(|&triangle| ray_triangle(origin, direction, triangle)),
            );
        }
    }

    fn ball_hit(
        &self,
        triangles: &[Triangle],
        origin: DVec3,
        direction: DVec3,
        radius: f64,
        first: &mut f64,
    ) {
        let padding = DVec3::splat(radius);
        let bounds = Bounds { min: self.bounds.min - padding, max: self.bounds.max + padding };
        let Some((lo, hi)) = bounds.ray(origin, direction) else { return };
        let interval = (lo.max(0.0), hi.min(first.min(1.0)));
        if interval.0 > interval.1 {
            return;
        }
        if let Some(children) = &self.children {
            for child in children.as_ref() {
                child.ball_hit(triangles, origin, direction, radius, first);
            }
        } else {
            for &triangle in &triangles[self.first..self.end] {
                let bounds = Bounds::of(&[triangle]);
                let padded = Bounds { min: bounds.min - padding, max: bounds.max + padding };
                let Some((lo, hi)) = padded.ray(origin, direction) else { continue };
                let lo = lo.max(interval.0);
                let hi = hi.min(first.min(interval.1));
                if lo <= hi {
                    if let Some(hit) = triangle_ball_hit(triangle, origin, direction, radius, lo, hi) {
                        *first = hit;
                    }
                }
            }
        }
    }
}

/// An undirected surface for open meshes and a volume for closed, consistently wound meshes.
pub struct TriangleMesh {
    triangles: Vec<Triangle>,
    root: Node,
    closed: bool,
}

impl TriangleMesh {
    /// Builds a collision index from validated vertex indices, omitting degenerate faces.
    pub fn new(data: &MeshData) -> Option<Self> {
        let mut triangles: Vec<_> = data
            .triangles
            .iter()
            .map(|face| face.map(|i| DVec3::from_array(data.vertices[i as usize])))
            .filter(|&[a, b, c]| (b - a).cross(c - a).length_squared() > 0.0)
            .collect();
        if triangles.is_empty() {
            return None;
        }
        let closed = triangles.len() == data.triangles.len() && data.open_edge_count() == 0;
        let root = Node::build(&mut triangles, 0);
        Some(Self { triangles, root, closed })
    }

    /// Returns the local bounds of the indexed triangles.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        (self.root.bounds.min, self.root.bounds.max)
    }

    /// Returns the first fraction along a finite centre displacement where a ball reaches the mesh.
    pub fn ball_hit(&self, origin: DVec3, direction: DVec3, radius: f64) -> Option<f64> {
        let radius = radius + 1e-9;
        if self.nearest(origin).distance(origin) <= radius {
            return Some(0.0);
        }
        let mut first = f64::INFINITY;
        self.root.ball_hit(&self.triangles, origin, direction, radius, &mut first);
        first.is_finite().then_some(first)
    }

    /// Nearby facets are selected by the same BVH as distance and swept-ball queries.
    pub(crate) fn facets_near(&self, point: DVec3, radius: f64, mut visit: impl FnMut(Triangle, f64)) {
        self.root.facets_near(&self.triangles, point, radius * radius, &mut visit);
    }

    /// Closest point on the indexed surface, including for a query inside a closed mesh.
    pub fn nearest_surface(&self, point: DVec3) -> DVec3 {
        let mut best = (point, f64::INFINITY, DVec3::ZERO);
        self.root.nearest(&self.triangles, point, &mut best);
        best.0
    }

    /// Returns the closest surface point, or the query point if it is inside a closed mesh.
    pub fn nearest(&self, point: DVec3) -> DVec3 {
        let nearest = self.nearest_surface(point);
        if self.closed
            && self.root.bounds.distance_squared(point) == 0.0
            && nearest.distance_squared(point) > 1e-20
        {
            let direction =
                DVec3::new(0.547_722_557_505_166_1, 0.632_455_532_033_675_9, std::f64::consts::FRAC_1_SQRT_2);
            let hits = self.crossings(point, direction);
            if hits.iter().filter(|&&time| time > 0.0).count() % 2 == 1 {
                return point;
            }
        }
        nearest
    }

    /// Returns the normal of the closest face, oriented toward the supplied exterior direction.
    pub fn normal(&self, point: DVec3, toward_air: DVec3) -> Option<DVec3> {
        let mut best = (point, f64::INFINITY, DVec3::ZERO);
        self.root.nearest(&self.triangles, point, &mut best);
        let normal = best.2.try_normalize()?;
        Some(if normal.dot(toward_air) < 0.0 { -normal } else { normal })
    }

    fn crossings(&self, origin: DVec3, direction: DVec3) -> Vec<f64> {
        let mut hits = Vec::new();
        self.root.crossings(&self.triangles, origin, direction, &mut hits);
        hits.sort_unstable_by(f64::total_cmp);
        hits.dedup_by(|a, b| (*a - *b).abs() <= 1e-10);
        hits
    }

    /// Visits the solid spans or surface intersections of an infinite local-space line.
    pub fn for_each_span(&self, origin: DVec3, direction: DVec3, mut visit: impl FnMut((f64, f64))) {
        let hits = self.crossings(origin, direction);
        if self.closed && hits.len().is_multiple_of(2) {
            for pair in hits.chunks_exact(2) {
                visit((pair[0], pair[1]));
            }
        } else {
            for hit in hits {
                visit((hit, hit));
            }
        }
    }
}

fn triangle_ball_hit(
    triangle: Triangle,
    origin: DVec3,
    direction: DVec3,
    radius: f64,
    entry: f64,
    exit: f64,
) -> Option<f64> {
    let distance2 = |time: f64| {
        let point = origin + time * direction;
        point.distance_squared(closest_on_triangle(point, triangle))
    };
    let radius2 = radius * radius;
    if distance2(entry) <= radius2 {
        return Some(entry);
    }
    // The squared distance to a triangle is convex along a line. Minimizing it also finds
    // face, edge and vertex tangencies where there is no sign change.
    let (mut left, mut right) = (entry, exit);
    for _ in 0..48 {
        let third = (right - left) / 3.0;
        if distance2(left + third) <= distance2(right - third) {
            right -= third;
        } else {
            left += third;
        }
    }
    right = (left + right) * 0.5;
    if distance2(right) > radius2 {
        return None;
    }
    left = entry;
    for _ in 0..40 {
        let mid = (left + right) * 0.5;
        if distance2(mid) <= radius2 {
            right = mid;
        } else {
            left = mid;
        }
    }
    Some(right)
}

#[allow(clippy::many_single_char_names)] // Conventional Moller-Trumbore names.
fn ray_triangle(origin: DVec3, direction: DVec3, [a, b, c]: Triangle) -> Option<f64> {
    let u = b - a;
    let v = c - a;
    let cross = direction.cross(v);
    let determinant = u.dot(cross);
    if determinant.abs() <= 1e-14 * direction.length() * u.length() * v.length() {
        return None;
    }
    let relative = origin - a;
    let weights_u = relative.dot(cross) / determinant;
    let cross = relative.cross(u);
    let weights_v = direction.dot(cross) / determinant;
    let epsilon = 1e-10;
    (weights_u >= -epsilon && weights_v >= -epsilon && weights_u + weights_v <= 1.0 + epsilon)
        .then(|| v.dot(cross) / determinant)
}

pub(crate) fn closest_on_triangle(point: DVec3, [a, b, c]: Triangle) -> DVec3 {
    let ab = b - a;
    let ac = c - a;
    let normal = ab.cross(ac);
    let relative = point - a;
    let distance = relative.dot(normal) / normal.length_squared();
    let projected = point - normal * distance;
    if (b - a).cross(projected - a).dot(normal) >= 0.0
        && (c - b).cross(projected - b).dot(normal) >= 0.0
        && (a - c).cross(projected - c).dot(normal) >= 0.0
    {
        return projected;
    }
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .map(|(from, to)| {
            let edge = to - from;
            from + edge * ((point - from).dot(edge) / edge.length_squared()).clamp(0.0, 1.0)
        })
        .min_by(|a, b| point.distance_squared(*a).total_cmp(&point.distance_squared(*b)))
        .unwrap_or(a)
}
