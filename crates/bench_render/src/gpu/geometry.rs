use super::{Vertex, WorkpieceDraw};
use crate::camera::Camera;
use crate::scene::{Node, Scene};
use bench_config::definition::{triangle_vertices, Shape};
use bench_workpiece::materials::MaterialCategory;
use bench_workpiece::mesh::MeshData;
use bench_workpiece::types::MaterialId;
use glam::{DAffine3, DVec3};
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

#[allow(clippy::needless_pass_by_value)] // the call takes ownership of the context
pub(super) fn vertices(
    scene: &Scene,
    camera: &Camera,
    mesh: Option<WorkpieceDraw<'_>>,
) -> Result<Vec<Vertex>, String> {
    let mut vertices = Vec::new();
    for node in &scene.nodes {
        append_node(&mut vertices, node, camera, &scene.meshes)?;
    }
    if let Some(WorkpieceDraw { meshes, materials, material_colors, machine_from_stock }) = mesh {
        let styles: Vec<_> = (0..=u8::MAX)
            .map(|id| {
                let material = materials.get(MaterialId(id));
                let rgb = material_colors
                    .get(&id)
                    .copied()
                    .or_else(|| material.map(|material| material.color_srgb))
                    .unwrap_or([166, 172, 180]);
                let [r, g, b] = rgb.map(srgb_to_linear);
                let finish = match material.map(|material| material.category) {
                    Some(MaterialCategory::Metal) => [0.9, 0.35],
                    Some(MaterialCategory::Plastic) => [0.02, 0.50],
                    Some(MaterialCategory::Wood | MaterialCategory::Paper) => [0.0, 0.82],
                    _ => [0.0, 0.62],
                };
                DrawStyle { color: [r, g, b, 1.0], finish, label: 3 << 16 | 1 }
            })
            .collect();
        // One reservation instead of repeated regrowth of a potentially huge vertex list.
        vertices.reserve(meshes.iter().map(|mesh| mesh.indices.len()).sum());
        for mesh in meshes {
            let origin = DVec3::from_array(mesh.origin);
            for &index in &mesh.indices {
                let index = index as usize;
                let position = DVec3::from_array(mesh.positions[index].map(f64::from));
                let normal = DVec3::from_array(mesh.normals[index].map(f64::from));
                let style = styles[mesh.material[index] as usize];
                vertices.push(vertex(camera, machine_from_stock, origin + position, normal, style));
            }
        }
    }
    Ok(vertices)
}

fn srgb_to_linear(byte: u8) -> f32 {
    let srgb = f32::from(byte) / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

fn append_node(
    vertices: &mut Vec<Vertex>,
    node: &Node,
    camera: &Camera,
    meshes: &BTreeMap<String, MeshData>,
) -> Result<(), String> {
    let transform = DAffine3::from_cols_array(&node.transform);
    let finish = if node.label >> 16 == 2 { [0.7, 0.40] } else { [0.1, 0.64] };
    let style = DrawStyle { color: node.color, finish, label: node.label };
    let mut triangle = |points: [DVec3; 3], normals: [DVec3; 3]| {
        for (point, normal) in points.into_iter().zip(normals) {
            vertices.push(vertex(camera, transform, point, normal, style));
        }
    };
    match &node.shape {
        Shape::Box { size } => box_mesh(DVec3::from_array(*size) * 0.5, &mut triangle),
        Shape::Cylinder { radius, height } => radial_mesh(
            &[
                (0.0, -*height / 2.0, 0.0, -1.0),
                (*radius, -*height / 2.0, 0.0, -1.0),
                (*radius, -*height / 2.0, 1.0, 0.0),
                (*radius, *height / 2.0, 1.0, 0.0),
                (*radius, *height / 2.0, 0.0, 1.0),
                (0.0, *height / 2.0, 0.0, 1.0),
            ],
            &mut triangle,
        ),
        Shape::Sphere { radius } => round_mesh(*radius, 0.0, &mut triangle),
        Shape::Capsule { radius, height } => round_mesh(*radius, *height, &mut triangle),
        Shape::TrianglePrism { side, height } => triangle_prism(*side, *height, &mut triangle),
        Shape::MeshFile { path, scale } => {
            let mesh =
                meshes.get(path).ok_or_else(|| format!("camera scene mesh {path:?} was not loaded"))?;
            for indices in &mesh.triangles {
                let [a, b, c] =
                    indices.map(|index| DVec3::from_array(mesh.vertices[index as usize]) * *scale);
                if let Some(normal) = (b - a).cross(c - a).try_normalize() {
                    triangle([a, b, c], [normal; 3]);
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct DrawStyle {
    color: [f32; 4],
    finish: [f32; 2],
    label: u32,
}

fn vertex(camera: &Camera, transform: DAffine3, point: DVec3, normal: DVec3, style: DrawStyle) -> Vertex {
    let view = camera.point(transform.transform_point3(point));
    let normal = transform.transform_vector3(normal).normalize_or_zero();
    Vertex {
        clip: camera.clip(view),
        position_camera: view.as_vec3().to_array(),
        normal: camera.direction(normal).as_vec3().to_array(),
        color: style.color,
        finish: style.finish,
        label: style.label,
    }
}

type Triangle<'a> = dyn FnMut([DVec3; 3], [DVec3; 3]) + 'a;

fn triangle_prism(side: f64, height: f64, triangle: &mut Triangle<'_>) {
    let points = triangle_vertices(side);
    let at = |z| points.map(|[x, y]| DVec3::new(x, y, z));
    let top = at(height * 0.5);
    let bottom = at(-height * 0.5);
    triangle(top, [DVec3::Z; 3]);
    triangle([bottom[2], bottom[1], bottom[0]], [-DVec3::Z; 3]);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let outward = (bottom[b] - bottom[a]).cross(DVec3::Z).normalize_or_zero();
        triangle([bottom[a], bottom[b], top[b]], [outward; 3]);
        triangle([bottom[a], top[b], top[a]], [outward; 3]);
    }
}

fn box_mesh(half: DVec3, triangle: &mut Triangle<'_>) {
    for axis in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut normal = DVec3::ZERO;
            normal[axis] = sign;
            let corner = |a: f64, b: f64| {
                let mut point = DVec3::ZERO;
                point[axis] = sign * half[axis];
                point[(axis + 1) % 3] = a * half[(axis + 1) % 3];
                point[(axis + 2) % 3] = b * half[(axis + 2) % 3];
                point
            };
            let [a, b, c, d] = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            triangle([a, b, c], [normal; 3]);
            triangle([a, c, d], [normal; 3]);
        }
    }
}

fn round_mesh(radius: f64, cylinder_height: f64, triangle: &mut Triangle<'_>) {
    let mut rings = Vec::with_capacity(26);
    for half in [-1.0, 1.0] {
        let start = if half < 0.0 { -FRAC_PI_2 } else { 0.0 };
        for index in 0..=12 {
            let latitude = start + PI * f64::from(index) / 24.0;
            let (z, r) = latitude.sin_cos();
            rings.push((radius * r, radius * z + half * cylinder_height / 2.0, r, z));
        }
    }
    radial_mesh(&rings, triangle);
}

fn radial_mesh(rings: &[(f64, f64, f64, f64)], triangle: &mut Triangle<'_>) {
    for band in rings.windows(2) {
        for sector in 0..32 {
            let point = |ring: usize, sector: i32| {
                let (radius, z, normal_radius, normal_z) = band[ring];
                let (sine, cosine) = (TAU * f64::from(sector) / 32.0).sin_cos();
                (
                    DVec3::new(radius * cosine, radius * sine, z),
                    DVec3::new(normal_radius * cosine, normal_radius * sine, normal_z),
                )
            };
            let [(a, na), (b, nb), (c, nc), (d, nd)] =
                [point(0, sector), point(0, sector + 1), point(1, sector + 1), point(1, sector)];
            triangle([a, b, c], [na, nb, nc]);
            triangle([a, c, d], [na, nc, nd]);
        }
    }
}
