//! Closed meshes of the stock shapes the lattice cannot hold as they are (spec 07 stock section): tubes, extruded
//! polygons and rotated stock. Round shapes are polygons whose chords stay within [`CHORD_ERROR_MM`].
use crate::mesh::{MeshData, MeshError, StockMesh};
use glam::{DQuat, DVec3, EulerRot};

/// Largest distance between a round surface and its polygon, mm.
pub const CHORD_ERROR_MM: f64 = 0.001;

/// Most points an extruded polygon may have.
pub const MAX_OUTLINE_POINTS: usize = 2_000;

/// The points of a circle of `radius` around the origin, counter-clockwise.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn circle(radius: f64) -> Vec<[f64; 2]> {
    let half_angle = (1.0 - CHORD_ERROR_MM / radius.max(CHORD_ERROR_MM)).clamp(-1.0, 1.0).acos();
    // A multiple of four keeps the extreme points on both axes, so the bounding box is exact.
    let quarter = ((std::f64::consts::FRAC_PI_4 / half_angle.max(1e-6)).ceil() as u32).clamp(16, 1024);
    let count = quarter * 4;
    (0..count)
        .map(|i| {
            let angle = std::f64::consts::TAU * f64::from(i) / f64::from(count);
            [radius * libm::cos(angle), radius * libm::sin(angle)]
        })
        .collect()
}

/// The outline moved so that its height runs along `axis` (0, 1 or 2), keeping the triangles' orientation.
fn place(point: [f64; 2], along: f64, axis: usize) -> [f64; 3] {
    let mut out = [0.0; 3];
    out[(axis + 1) % 3] = point[0];
    out[(axis + 2) % 3] = point[1];
    out[axis] = along;
    out
}

/// Both end rings of the outlines: the lower vertices of every outline, then the upper ones.
fn rings(outlines: &[&[[f64; 2]]], height: f64, axis: usize) -> Vec<[f64; 3]> {
    let mut vertices = Vec::new();
    for along in [0.0, height] {
        for outline in outlines {
            vertices.extend(outline.iter().map(|p| place(*p, along, axis)));
        }
    }
    vertices
}

/// A tube along `axis`; `inner_radius` must be smaller than `outer_radius`.
///
/// # Errors
/// [`MeshError`] when the result is not a closed mesh.
#[allow(clippy::cast_possible_truncation)]
pub fn tube(outer_radius: f64, inner_radius: f64, length: f64, axis: usize) -> Result<StockMesh, MeshError> {
    let outer = circle(outer_radius);
    let n = outer.len() as u32;
    // Same angles on both circles, so every cap piece is a quad.
    let inner: Vec<[f64; 2]> = outer.iter().map(|p| p.map(|c| c * inner_radius / outer_radius)).collect();
    let vertices = rings(&[&outer, &inner], length, axis);
    // Vertex ring offsets: outer low, inner low, outer high, inner high.
    let (ol, il, oh, ih) = (0, n, 2 * n, 3 * n);
    let mut triangles = Vec::with_capacity(8 * n as usize);
    for i in 0..n {
        let j = (i + 1) % n;
        let mut quad = |a: u32, b: u32, c: u32, d: u32| {
            triangles.push([a, b, c]);
            triangles.push([a, c, d]);
        };
        quad(ol + i, ol + j, oh + j, oh + i);
        quad(il + j, il + i, ih + i, ih + j);
        quad(oh + i, oh + j, ih + j, ih + i);
        quad(ol + j, ol + i, il + i, il + j);
    }
    StockMesh::new(MeshData { vertices, triangles })
}

/// Twice the signed area of the triangle `a b c`.
fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether the segments `a b` and `c d` cross or touch.
fn segments_meet(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let overlap = |k: usize| a[k].min(b[k]) <= c[k].max(d[k]) && c[k].min(d[k]) <= a[k].max(b[k]);
    turn(a, b, c) * turn(a, b, d) <= 0.0 && turn(c, d, a) * turn(c, d, b) <= 0.0 && overlap(0) && overlap(1)
}

/// The triangles of a simple counter-clockwise polygon, by ear clipping.
#[allow(clippy::many_single_char_names)] // the corners of an ear
fn ears(points: &[[f64; 2]]) -> Option<Vec<[usize; 3]>> {
    let mut left: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(points.len().saturating_sub(2));
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
            let (pa, pb, pc) = (points[a], points[b], points[c]);
            turn(pa, pb, pc) > 0.0
                && left.iter().filter(|&&p| p != a && p != b && p != c).all(|&p| {
                    let q = points[p];
                    turn(pa, pb, q) < 0.0 || turn(pb, pc, q) < 0.0 || turn(pc, pa, q) < 0.0
                })
        })?;
        triangles.push([left[(ear + n - 1) % n], left[ear], left[(ear + 1) % n]]);
        left.remove(ear);
    }
    triangles.push([left[0], left[1], left[2]]);
    Some(triangles)
}

/// A simple polygon in the XY plane extruded to `height` along Z. Either winding is accepted.
///
/// # Errors
/// [`MeshError::Unreadable`] for fewer than three or too many points, or an outline that crosses itself.
pub fn extrusion(points: &[[f64; 2]], height: f64) -> Result<StockMesh, MeshError> {
    prism(points, height, 2)
}

/// As [`extrusion`], along `axis`: the outline lies in the plane of the two other axes, in the order X Y Z
/// following the axis.
///
/// # Errors
/// As [`extrusion`].
#[allow(clippy::cast_possible_truncation)]
pub fn prism(points: &[[f64; 2]], height: f64, axis: usize) -> Result<StockMesh, MeshError> {
    let bad = |why: &str| MeshError::Unreadable(why.to_owned());
    let n = points.len();
    if !(3..=MAX_OUTLINE_POINTS).contains(&n) {
        return Err(bad("an extruded outline needs 3 to 2000 points"));
    }
    for i in 0..n {
        // Edges that share no end must not meet.
        for j in i + 2..n {
            if (j + 1) % n != i
                && segments_meet(points[i], points[(i + 1) % n], points[j], points[(j + 1) % n])
            {
                return Err(bad("the outline crosses itself"));
            }
        }
    }
    let mut outline = points.to_vec();
    if (0..n).map(|i| turn([0.0, 0.0], points[i], points[(i + 1) % n])).sum::<f64>() < 0.0 {
        outline.reverse();
    }
    let caps = ears(&outline).ok_or_else(|| bad("the outline encloses no simple area"))?;
    let vertices = rings(&[&outline], height, axis);
    let n = n as u32;
    let mut triangles = Vec::new();
    for [a, b, c] in caps.into_iter().map(|t| t.map(|i| i as u32)) {
        triangles.push([a, c, b]);
        triangles.push([n + a, n + b, n + c]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.push([i, j, n + j]);
        triangles.push([i, n + j, n + i]);
    }
    StockMesh::new(MeshData { vertices, triangles })
}

/// The mesh turned by `degrees` about X, then Y, then Z, and moved back to the origin.
///
/// # Errors
/// [`MeshError`] when the result is not a closed mesh.
pub fn rotated(mesh: &StockMesh, degrees: [f64; 3]) -> Result<StockMesh, MeshError> {
    let [x, y, z] = degrees.map(f64::to_radians);
    let turn = DQuat::from_euler(EulerRot::ZYX, z, y, x);
    let mut data = mesh.data().clone();
    for v in &mut data.vertices {
        // Rounded to a nanometre: a quarter turn then lands exactly on the lattice again.
        *v = (turn * DVec3::from_array(*v)).to_array().map(|c| (c * 1e6).round() / 1e6);
    }
    StockMesh::new(data)
}
