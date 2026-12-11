//! Part of `contour`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) fn contour(
    tiles: &[&dyn TileView],
    dims: &LatticeDims,
    level: i8,
    epoch: u32,
    region: Option<Aabb>,
    max_candidates: Option<usize>,
) -> Option<SurfaceMesh> {
    let pitch = dims.pitch_at(level);
    // Cells next to a retained Hermite crossing use crossings one node beyond the requested region.
    let node_limits = region.map(|bounds| {
        let min = ((bounds.min - dims.origin) / pitch).floor().as_ivec3().saturating_sub(IVec3::splat(2));
        let max = ((bounds.max - dims.origin) / pitch).ceil().as_ivec3().saturating_add(IVec3::splat(2));
        (min, max)
    });
    let tiles: BTreeMap<_, _> = tiles.iter().map(|&tile| (tile.id(), tile)).collect();
    let counts = [Axis::X, Axis::Y, Axis::Z].map(|axis| dims.rays_along(axis, level) as i32);
    let single_tiles = [Axis::X, Axis::Y, Axis::Z].map(|axis| {
        let mut matches = tiles.values().filter(|tile| tile.id().axis == axis);
        let tile = *matches.next()?;
        (tile.id().level == level && matches.next().is_none()).then(|| RayPlane::new(tile))
    });
    let mut lattice = Lattice {
        pitch,
        level,
        source_levels: tiles.keys().map(|id| id.level).collect(),
        tiles,
        single_tiles,
        occupancy: None,
        counts,
        cell_size: dims.cell_side(),
        max_layers: [Axis::X, Axis::Y, Axis::Z].map(|axis| dims.layers(axis) - 1),
    };
    let node_count = counts.into_iter().map(|n| n as usize).fold(1usize, usize::saturating_mul);
    if node_count <= 100_000 && lattice.max_layers[2] == 0 {
        let [width, height, depth] = counts;
        let mut occupancy = Vec::with_capacity(node_count);
        let heights: Vec<_> = (0..depth).map(|z| (f64::from(z) * pitch) as f32).collect();
        for y in 0..height {
            for x in 0..width {
                let ray = lattice.ray(Axis::Z, IVec3::new(x, y, 0), 0);
                let mut interval = 0;
                for &height in &heights {
                    while ray.get(interval).is_some_and(|span| span.hi <= height) {
                        interval += 1;
                    }
                    occupancy.push(ray.get(interval).is_some_and(|span| span.contains(height)));
                }
            }
        }
        lattice.occupancy = Some(occupancy);
    }
    let mut candidates = Vec::with_capacity(node_count / 4);
    let mut scans = 0usize;
    let mut mark_edge = |axis: Axis, node: IVec3, boundary: Option<(Interval, f32, bool)>| {
        scans += 1;
        if max_candidates
            .is_some_and(|budget| scans > budget.saturating_mul(16) || candidates.len() >= budget)
        {
            return None;
        }
        if node_limits.is_some_and(|(lo, hi)| node.cmplt(lo).any() || node.cmpgt(hi).any()) {
            return Some(());
        }
        if let Some(entering) = lattice.edge_orientation(axis, node) {
            let exact = boundary.and_then(|(interval, endpoint, is_lower)| {
                (entering == is_lower).then_some((f64::from(endpoint), interval.material, interval.tag))
            });
            candidates.push((axis, node.to_array(), entering, exact));
        }
        Some(())
    };
    for tile in lattice.tiles.values() {
        let id = tile.id();
        let (a, b) = id.axis.plane_axes();
        let edge = i32::from(tile.edge());
        for j in 0..edge {
            for i in 0..edge {
                let Some(ray) = tile.ray((j * edge + i) as usize) else { continue };
                if ray.is_empty() {
                    continue;
                }
                let delta = i32::from(id.level) - i32::from(level);
                let (u, v) = (id.u * edge + i, id.v * edge + j);
                let (u, v, span) = if delta < 0 {
                    let step = 1 << -delta;
                    if u % step != 0 || v % step != 0 {
                        continue;
                    }
                    (u / step, v / step, 1)
                } else {
                    (u << delta, v << delta, 1 << delta)
                };
                let clip = |index: i32, component: usize| {
                    node_limits.map_or(index..index + span, |(lo, hi)| {
                        index.max(lo[component])..(index + span).min(hi[component].saturating_add(1))
                    })
                };
                for ob in clip(v, b.component()) {
                    for oa in clip(u, a.component()) {
                        let mut node = IVec3::ZERO;
                        node[a.component()] = oa;
                        node[b.component()] = ob;
                        for &interval in ray {
                            for (endpoint, is_lower) in [(interval.lo, true), (interval.hi, false)] {
                                let position = f64::from(endpoint) / pitch;
                                node[id.axis.component()] = ((position - 1e-5).ceil() as i32) - 1;
                                mark_edge(id.axis, node, Some((interval, endpoint, is_lower)))?;
                                if (position - position.round()).abs() < 1e-5 {
                                    node[id.axis.component()] += 1;
                                    mark_edge(id.axis, node, Some((interval, endpoint, is_lower)))?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // A resampled coarse ray repeats across several output nodes, so the three ray sets need not agree
    // there. Occupancy comes from the Z rays: mark every X and Y edge where neighbouring columns differ,
    // or the surface has holes. Edges with a matching ray endpoint keep that exact crossing.
    for tile in lattice.tiles.values() {
        let id = tile.id();
        if id.axis != Axis::Z || id.level <= level {
            continue;
        }
        let span = 1 << (i32::from(id.level) - i32::from(level));
        let side = i32::from(tile.edge()) * span;
        let low = IVec3::new(id.u * side, id.v * side, 0);
        let mut high = IVec3::new(low.x + side, low.y + side, 0);
        high = high.min(IVec3::new(counts[0], counts[1], 0));
        let (x_range, y_range) = node_limits.map_or((low.x..high.x, low.y..high.y), |(lo, hi)| {
            (
                low.x.max(lo.x)..high.x.min(hi.x.saturating_add(1)),
                low.y.max(lo.y)..high.y.min(hi.y.saturating_add(1)),
            )
        });
        for y in y_range {
            for x in x_range.clone() {
                let column = IVec3::new(x, y, 0);
                let own = lattice.ray(Axis::Z, column, id.w);
                for (axis, step) in [(Axis::X, -1), (Axis::X, 1), (Axis::Y, -1), (Axis::Y, 1)] {
                    let mut neighbour = column;
                    neighbour[axis.component()] += step;
                    let other = lattice.ray(Axis::Z, neighbour, id.w);
                    if own == other {
                        continue;
                    }
                    let mut edge = column.min(neighbour);
                    for z in differing_nodes(own, other, pitch) {
                        edge.z = z;
                        mark_edge(axis, edge, None)?;
                    }
                }
            }
        }
    }
    let endpoint_distance = |axis: Axis, node: Node, endpoint: Option<(f64, u8, u8)>| {
        let center = (f64::from(node[axis.component()]) + 0.5) * pitch;
        endpoint.map_or(f64::INFINITY, |(coordinate, _, _)| (coordinate - center).abs())
    };
    let mut keyed: Vec<_> = candidates
        .into_iter()
        .map(|c| {
            let distance = endpoint_distance(c.0, c.1, c.3);
            (c, distance)
        })
        .collect();
    keyed.sort_unstable_by(|(a, a_distance), (b, b_distance)| {
        (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| {
            a_distance.total_cmp(b_distance).then_with(|| match (a.3, b.3) {
                (Some(a), Some(b)) => a.0.total_cmp(&b.0).then_with(|| (a.1, a.2).cmp(&(b.1, b.2))),
                _ => std::cmp::Ordering::Equal,
            })
        })
    });
    let mut candidates: Vec<_> = keyed.into_iter().map(|(c, _)| c).collect();
    candidates.dedup_by_key(|edge| (edge.0, edge.1));
    let mut vertices = Vertices::new(counts);
    vertices.cells.reserve(candidates.len());
    let mut faces = Vec::with_capacity(candidates.len());
    let mut cross_set_disagreements = 0;
    for (axis, node, entering, candidate) in candidates {
        let node = IVec3::from_array(node);
        let crossing = lattice.crossing(axis, node, entering, candidate);
        cross_set_disagreements += u64::from(!crossing.exact);
        let normal = lattice.normal(axis, node, crossing);
        let mut face = adjacent(node, axis).map(|cell| {
            let index = vertices.index(cell);
            vertices.cells[index as usize].1.accumulate(crossing, normal);
            index
        });
        if crossing.entering {
            face.reverse();
        }
        let point = crossing.position + dims.origin;
        if region.is_none_or(|bounds| point.cmpge(bounds.min).all() && point.cmplt(bounds.max).all()) {
            faces.push(face);
        }
    }
    let version = lattice.tiles.values().map(|tile| tile.version()).max().unwrap_or_default();
    let mut mesh = SurfaceMesh {
        origin: dims.origin.to_array(),
        epoch,
        version,
        level: lattice.source_levels.first().copied().unwrap_or(level),
        upsampled: lattice.source_levels.last().is_some_and(|&source| source > level),
        cross_set_disagreements,
        positions: Vec::with_capacity(vertices.cells.len()),
        normals: Vec::with_capacity(vertices.cells.len()),
        material: Vec::with_capacity(vertices.cells.len()),
        tags: Vec::with_capacity(vertices.cells.len()),
        indices: Vec::with_capacity(faces.len() * 6),
    };
    let cells = vertices.cells;
    let mut cell_order: Vec<_> = if region.is_some() {
        let mut used = vec![false; cells.len()];
        for index in faces.iter().flatten() {
            used[*index as usize] = true;
        }
        used.into_iter().enumerate().filter_map(|(index, hit)| hit.then_some(index)).collect()
    } else {
        (0..cells.len()).collect()
    };
    cell_order.sort_unstable_by_key(|&index| cells[index].0);
    let mut indices = vec![0; cells.len()];
    for old_index in cell_order {
        let (node, vertex) = &cells[old_index];
        indices[old_index] = mesh.positions.len() as u32;
        mesh.positions.push(vertex.position(*node, pitch).as_vec3().to_array());
        mesh.normals.push(vertex.normals.normalize_or_zero().as_vec3().to_array());
        mesh.material.push(vertex.material);
        mesh.tags.push(vertex.tag);
    }
    for face in faces {
        let [a, b, c, d] = face.map(|index| indices[index as usize]);
        let position = |index: u32| glam::Vec3::from_array(mesh.positions[index as usize]);
        if position(a).distance_squared(position(c)) <= position(b).distance_squared(position(d)) {
            mesh.indices.extend([a, b, c, a, c, d]);
        } else {
            mesh.indices.extend([a, b, d, b, c, d]);
        }
    }
    Some(mesh)
}
