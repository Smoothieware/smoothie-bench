//! Compact display surface for a bar centred on the Z axis. Use the actual transverse
//! ray endpoints, not an axisymmetric reconstruction from one side of the part.
//! Every angle keeps its own radius so a helix stays a helix.
use super::surface::SurfaceMesh;
use crate::{lattice::LatticeDims, tile::TileView, Axis};
use std::f64::consts::TAU;

const SIDES: usize = 192;
type Ring = [f32; SIDES];

/// Build an outside contour only for solid bars. The general extractor handles
/// bores, disconnected sections, very large parts and incomplete publications.
pub fn bar_mesh(tiles: &[&dyn TileView], dims: &LatticeDims, epoch: u32, budget: usize) -> Option<SurfaceMesh> {
    let count = dims.rays_along(Axis::Z, 0) as usize;
    if count > 24001 || count < 2 { return None; }
    let centre = dims.extent * 0.5;
    let mut rings = vec![[0.0; SIDES]; count];
    let mut errors = vec![[f32::INFINITY; SIDES]; count];
    let mut material = 0;
    let mut version = 0;
    let mut levels = (i8::MAX, i8::MIN);
    let mut occupied = vec![false; count];
    for tile in tiles {
        version = version.max(tile.version());
        let id = tile.id();
        if id.axis == Axis::Z { continue; }
        levels = (levels.0.min(id.level), levels.1.max(id.level));
        let step = dims.pitch_at(id.level);
        let edge = i32::from(tile.edge());
        let (low, high) = dims.layer_bounds(id.w);
        let x_ray = id.axis == Axis::X;
        let (along, across) = if x_ray { (centre.x, centre.y) } else { (centre.y, centre.x) };
        for j in 0..edge {
            let z = f64::from(id.v * edge + j) * step / dims.pitch;
            if z.fract().abs() > 1e-6 && z.fract() < 0.999999 { continue; }
            let row = z.round() as usize;
            if row >= count { continue; }
            for i in 0..edge {
                let Some(ray) = tile.ray((j * edge + i) as usize) else { continue };
                if ray.is_empty() { continue; }
                let offset = f64::from(id.u * edge + i) * step - across;
                // The ray nearest the axis must pass through the core. Never
                // cover a centre hole with a solid cap.
                if offset.abs() <= step * 0.5 && low <= along && along < high {
                    occupied[row] |= ray.iter().any(|r| r.contains(along as f32));
                }
                let first = ray.first()?;
                let last = ray.last()?;
                material = first.material;
                for (p, sign) in [(f64::from(first.lo), -1.0), (f64::from(last.hi), 1.0)] {
                    // Cell boundaries split intervals. They aren't machined surfaces.
                    if (id.w > 0 && p <= low + 1e-5) ||
                        (id.w + 1 < dims.layers(id.axis) && p >= high - 1e-5) { continue; }
                    let d = p - along;
                    if d * sign < offset.abs() * 0.95 { continue; }
                    let (x, y) = if x_ray { (d, offset) } else { (offset, d) };
                    let angle = y.atan2(x) * SIDES as f64 / TAU;
                    let bin = (angle.round() as i32).rem_euclid(SIDES as i32) as usize;
                    let error = (angle - angle.round()).abs() as f32;
                    if error < errors[row][bin] {
                        errors[row][bin] = error;
                        rings[row][bin] = (x*x + y*y).sqrt() as f32;
                    }
                }
            }
        }
    }
    let mut rows = Vec::new();
    for (z, ring) in rings.iter_mut().enumerate() {
        let samples: Vec<_> = (0..SIDES).filter(|&i| ring[i] > 0.0).collect();
        if samples.is_empty() { continue; }
        if samples.len() < 8 { continue; }
        if !occupied[z] && levels.0 == levels.1 { return None; }
        // Coarser cells may not contribute on every axial plane. Skip partial
        // rings; interpolate only short angular gaps across the wrap seam.
        let mut complete = true;
        for (&a, &b) in samples.iter().zip(samples.iter().cycle().skip(1)) {
            let span = (b + SIDES - a) % SIDES;
            if span > SIDES / 8 { complete = false; break; }
            for k in 1..span {
                ring[(a+k)%SIDES] = ring[a] + (ring[b]-ring[a]) * k as f32 / span as f32;
            }
        }
        if complete { rows.push(z); }
    }
    let first = *rows.first()?;
    let last = *rows.last()?;
    if first == last || !occupied[first..=last].iter().any(|&v| v) { return None; }
    let max_gap = 1usize << levels.1.clamp(0, 6);
    if rows.windows(2).any(|w| w[1]-w[0] > max_gap) { return None; }
    let mut mesh = SurfaceMesh {
        epoch, version, level: levels.0, upsampled: levels.0 != levels.1,
        origin: dims.origin.to_array(), ..SurfaceMesh::default()
    };
    let kept = simplify(&rings, &rows, dims.pitch as f32 * 0.35, budget / (2 * SIDES))?;
    let directions: Vec<_> = (0..SIDES).map(|i| (TAU * i as f64 / SIDES as f64).sin_cos()).collect();
    for (n, &row) in kept.iter().enumerate() {
        let z = row as f64 * dims.pitch;
        for (i, &(sin, cos)) in directions.iter().enumerate() {
            let r = f64::from(rings[row][i]);
            mesh.positions.push([(centre.x + r*cos) as f32, (centre.y + r*sin) as f32, z as f32]);
            if n > 0 {
                let a = ((n-1)*SIDES + i) as u32;
                let b = ((n-1)*SIDES + (i+1)%SIDES) as u32;
                let side = SIDES as u32;
                mesh.indices.extend([a,b,a+side,b,b+side,a+side]);
            }
        }
    }
    for (n, row) in [(0, first), (kept.len()-1, last)] {
        let c = mesh.positions.len() as u32;
        mesh.positions.push([centre.x as f32, centre.y as f32, (row as f64*dims.pitch) as f32]);
        for i in 0..SIDES {
            let a = (n*SIDES+i) as u32;
            let b = (n*SIDES+(i+1)%SIDES) as u32;
            mesh.indices.extend(if n == 0 { [c,b,a] } else { [c,a,b] });
        }
    }
    mesh.material.resize(mesh.positions.len(), material);
    crease_normals(&mut mesh);
    Some(mesh)
}

/// Keep the worst radial deviation in each span, across all azimuths. A long
/// straight shaft costs two rings; a thread gets samples at every changing edge.
fn simplify(rings: &[Ring], rows: &[usize], tolerance: f32, limit: usize) -> Option<Vec<usize>> {
    if limit < 2 { return None; }
    let mut keep = vec![false; rows.len()];
    let mut spans = vec![(0,rows.len()-1)];
    let mut total = 2;
    keep[0] = true;
    keep[rows.len()-1] = true;
    while let Some((a,b)) = spans.pop() {
        let mut worst = tolerance;
        let mut split = None;
        for k in a+1..b {
            let t = (rows[k]-rows[a]) as f32 / (rows[b]-rows[a]) as f32;
            for i in 0..SIDES {
                let start = rings[rows[a]][i];
                let error = (rings[rows[k]][i] - (start + t*(rings[rows[b]][i]-start))).abs();
                if error > worst { worst = error; split = Some(k); }
            }
        }
        if let Some(k) = split {
            total += 1;
            if total > limit { return None; }
            keep[k] = true;
            spans.extend([(a,k),(k,b)]);
        }
    }
    Some(rows.iter().enumerate().filter_map(|(i,&r)| keep[i].then_some(r)).collect())
}

/// Average adjacent face normals only inside a 40 degree crease. Split vertices
/// at shoulders and end caps so their lighting cannot bleed into the cylinder.
fn crease_normals(mesh: &mut SurfaceMesh) {
    use glam::Vec3;
    let mut groups = vec![Vec::<u32>::new(); mesh.positions.len()];
    let mut sums = vec![Vec3::ZERO; mesh.positions.len()];
    for face in mesh.indices.chunks_exact_mut(3) {
        let [a,b,c] = [face[0],face[1],face[2]].map(|i| Vec3::from_array(mesh.positions[i as usize]));
        let normal = (b-a).cross(c-a).normalize_or_zero();
        for index in face {
            let source = *index as usize;
            let alternatives = &mut groups[source];
            if let Some(&i) = alternatives.iter().find(|&&i| sums[i as usize].normalize_or_zero().dot(normal) > 0.766) {
                *index = i;
            } else {
                if !alternatives.is_empty() {
                    *index = mesh.positions.len() as u32;
                    mesh.positions.push(mesh.positions[source]);
                    mesh.material.push(mesh.material[source]);
                    sums.push(Vec3::ZERO);
                }
                alternatives.push(*index);
            }
            sums[*index as usize] += normal;
        }
    }
    mesh.normals = sums.into_iter().map(|n| n.normalize_or_zero().to_array()).collect();
}
