//! Dual contouring over an output lattice with Hermite crossings from the three ray sets.
use super::surface::SurfaceMesh;
use crate::lattice::LatticeDims;
use crate::tile::TileView;
use crate::types::{tile_edge, Aabb, Axis, Interval, TileId};
use glam::{DMat3, DVec3, IVec3};
use std::collections::{BTreeMap, BTreeSet};
mod part;
use part::contour;

type Node = [i32; 3];

#[derive(Clone, Copy)]
struct Crossing {
    position: DVec3,
    material: u8,
    tag: u8,
    entering: bool,
    exact: bool,
}

struct Lattice<'a> {
    pitch: f64,
    level: i8,
    tiles: BTreeMap<TileId, &'a dyn TileView>,
    source_levels: BTreeSet<i8>,
    single_tiles: [Option<RayPlane<'a>>; 3],
    occupancy: Option<Vec<bool>>,
    counts: [i32; 3],
    cell_size: f64,
    max_layers: [i32; 3],
}

struct RayPlane<'a> {
    id: TileId,
    edge: i32,
    rays: Vec<&'a [Interval]>,
}

impl<'a> RayPlane<'a> {
    fn new(tile: &'a dyn TileView) -> Self {
        let edge = i32::from(tile.edge());
        let rays = (0..(edge * edge) as usize).map(|index| tile.ray(index).unwrap_or(&[])).collect();
        Self { id: tile.id(), edge, rays }
    }
}

impl Lattice<'_> {
    fn ray(&self, axis: Axis, node: IVec3, layer: i32) -> &[Interval] {
        let (plane_a, plane_b) = axis.plane_axes();
        let a = node[plane_a.component()];
        let b = node[plane_b.component()];
        if !(0..self.counts[plane_a.component()]).contains(&a)
            || !(0..self.counts[plane_b.component()]).contains(&b)
        {
            return &[];
        }
        if let Some(plane) = &self.single_tiles[axis.component()] {
            let a = a - plane.id.u * plane.edge;
            let b = b - plane.id.v * plane.edge;
            if plane.id.w == layer && (0..plane.edge).contains(&a) && (0..plane.edge).contains(&b) {
                return plane.rays[(b * plane.edge + a) as usize];
            }
            return &[];
        }
        for &level in &self.source_levels {
            let delta = i32::from(level) - i32::from(self.level);
            let convert = |index: i32| if delta >= 0 { index >> delta } else { index << -delta };
            let (a, b) = (convert(a), convert(b));
            let edge = i32::from(tile_edge(level));
            let id = TileId { axis, level, u: a / edge, v: b / edge, w: layer };
            if let Some(tile) = self.tiles.get(&id) {
                return tile.ray((b % edge * edge + a % edge) as usize).unwrap_or(&[]);
            }
        }
        &[]
    }

    fn layer(&self, axis: Axis, position: f64) -> i32 {
        ((position / self.cell_size).floor() as i32).clamp(0, self.max_layers[axis.component()])
    }

    fn inside(&self, node: IVec3) -> bool {
        if let Some(occupancy) = &self.occupancy {
            let [width, height, depth] = self.counts;
            if node.x < 0
                || node.x >= width
                || node.y < 0
                || node.y >= height
                || node.z < 0
                || node.z >= depth
            {
                return false;
            }
            let index = ((node.y * width + node.x) * depth + node.z) as usize;
            return occupancy[index];
        }
        if !(0..self.counts[2]).contains(&node.z) {
            return false;
        }
        self.inside_from_rays(node)
    }

    fn inside_from_rays(&self, node: IVec3) -> bool {
        let z = f64::from(node.z) * self.pitch;
        let layer = self.layer(Axis::Z, z);
        let ray = self.ray(Axis::Z, node, layer);
        let z = z as f32;
        ray.get(ray.partition_point(|interval| interval.hi <= z)).is_some_and(|interval| interval.contains(z))
    }

    fn edge_orientation(&self, axis: Axis, node: IVec3) -> Option<bool> {
        let mut next = node;
        next[axis.component()] += 1;
        let first = self.inside(node);
        (first != self.inside(next)).then_some(!first)
    }

    fn crossing(
        &self,
        axis: Axis,
        node: IVec3,
        entering: bool,
        candidate: Option<(f64, u8, u8)>,
    ) -> Crossing {
        let along = axis.component();
        let low = f64::from(node[along]) * self.pitch;
        let high = low + self.pitch;
        let boundary = candidate.or_else(|| self.nearest_endpoint(axis, node, entering, low, high));
        let exact = boundary.is_some();
        let (coordinate, material, tag) = boundary.unwrap_or_else(|| {
            let mut inside = node;
            inside[along] += i32::from(entering);
            let z = f64::from(inside.z) * self.pitch;
            let layer = self.layer(Axis::Z, z);
            let (material, tag) = self
                .ray(Axis::Z, inside, layer)
                .iter()
                .find(|interval| interval.contains(z as f32))
                .map_or((0, 0), |interval| (interval.material, interval.tag));
            ((low + high) * 0.5, material, tag)
        });
        let mut position = node.as_dvec3() * self.pitch;
        position[along] = coordinate.clamp(low, high);
        Crossing { position, material, tag, entering, exact }
    }

    fn nearest_endpoint(
        &self,
        axis: Axis,
        node: IVec3,
        entering: bool,
        low: f64,
        high: f64,
    ) -> Option<(f64, u8, u8)> {
        let epsilon = self.pitch * 1e-5;
        let old = self.layer(axis, low - epsilon);
        let new = self.layer(axis, high + epsilon);
        let center = (low + high) * 0.5;
        let mut best = None;
        let mut min_distance = f64::INFINITY;
        for layer in old..=new {
            for interval in self.ray(axis, node, layer) {
                let position = f64::from(if entering { interval.lo } else { interval.hi });
                let distance = (position - center).abs();
                if position >= low - epsilon && position <= high + epsilon && distance < min_distance {
                    best = Some((position, interval.material, interval.tag));
                    min_distance = distance;
                }
            }
        }
        best
    }

    fn normal(&self, axis: Axis, node: IVec3, crossing: Crossing) -> DVec3 {
        let along = axis.component();
        let (a, b) = axis.plane_axes();
        let mut normal = axis.unit();
        for across in [a.component(), b.component()] {
            let mut deltas = [None; 2];
            for (slot, step) in deltas.iter_mut().zip([-1, 1]) {
                let mut neighbour = node;
                neighbour[across] += step;
                let position = crossing.position[along];
                if let Some((other, _, _)) = self.nearest_endpoint(
                    axis,
                    neighbour,
                    crossing.entering,
                    position - self.pitch,
                    position + self.pitch,
                ) {
                    *slot = Some((other - position) / (f64::from(step) * self.pitch));
                }
            }
            normal[across] = match deltas {
                [Some(left), Some(right)] => -(left + right) * 0.5,
                [Some(slope), None] | [None, Some(slope)] => -slope,
                [None, None] => 0.0,
            };
        }
        normal.normalize() * if crossing.entering { -1.0 } else { 1.0 }
    }
}

/// Node heights covered by exactly one of two Z rays.
fn differing_nodes(first: &[Interval], second: &[Interval], pitch: f64) -> impl Iterator<Item = i32> {
    let first_node = move |height: f32| {
        let mut node = (f64::from(height) / pitch).ceil() as i32;
        while (f64::from(node - 1) * pitch) as f32 >= height {
            node -= 1;
        }
        while ((f64::from(node) * pitch) as f32) < height {
            node += 1;
        }
        node
    };
    // Every interval bound toggles one ray's occupancy; between odd and even toggles of the merged list they differ.
    let mut toggles: Vec<i32> =
        first.iter().chain(second).flat_map(|span| [first_node(span.lo), first_node(span.hi)]).collect();
    toggles.sort_unstable();
    (0..toggles.len() / 2).flat_map(move |pair| toggles[pair * 2]..toggles[pair * 2 + 1])
}

/// Four cells around an increasing lattice edge, ordered around its positive axis.
fn adjacent(node: IVec3, axis: Axis) -> [Node; 4] {
    let a = (axis.component() + 1) % 3;
    let b = (axis.component() + 2) % 3;
    let mut low = node;
    low[a] -= 1;
    low[b] -= 1;
    let mut side_a = low;
    side_a[a] += 1;
    let mut side_b = low;
    side_b[b] += 1;
    [low.to_array(), side_a.to_array(), node.to_array(), side_b.to_array()]
}

struct Vertex {
    positions: DVec3,
    normals: DVec3,
    matrix: DMat3,
    rhs: DVec3,
    weight: f64,
    material: u8,
    tag: u8,
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            positions: DVec3::ZERO,
            normals: DVec3::ZERO,
            matrix: DMat3::ZERO,
            rhs: DVec3::ZERO,
            weight: 0.0,
            material: 0,
            tag: 0,
        }
    }
}

impl Vertex {
    fn accumulate(&mut self, crossing: Crossing, normal: DVec3) {
        let weight = if crossing.exact { 1.0 } else { 0.05 };
        self.positions += crossing.position * weight;
        self.normals += normal * weight;
        for i in 0..3 {
            *self.matrix.col_mut(i) += normal * normal[i] * weight;
        }
        self.rhs += normal * (normal.dot(crossing.position) * weight);
        self.weight += weight;
        self.material = crossing.material;
        self.tag = crossing.tag;
    }

    fn position(&self, node: Node, pitch: f64) -> DVec3 {
        let mass_point = self.positions / self.weight;
        let position = mass_point + solve_qef(self.matrix, self.rhs - self.matrix * mass_point);
        let min = IVec3::from_array(node).as_dvec3() * pitch;
        position.clamp(min, min + DVec3::splat(pitch))
    }
}

struct Vertices {
    cells: Vec<(Node, Vertex)>,
    lookup: VertexLookup,
}

enum VertexLookup {
    Dense { indices: Vec<u32>, counts: [usize; 3] },
    Sparse(BTreeMap<Node, u32>),
}

impl Vertices {
    fn new(counts: [i32; 3]) -> Self {
        let counts = counts.map(|n| n as usize + 2);
        let size = counts.into_iter().fold(1usize, usize::saturating_mul);
        let lookup = if size <= 200_000 {
            VertexLookup::Dense { indices: vec![u32::MAX; size], counts }
        } else {
            VertexLookup::Sparse(BTreeMap::new())
        };
        Self { cells: Vec::new(), lookup }
    }

    fn ordered_indices(&self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.cells.len());
        match &self.lookup {
            VertexLookup::Sparse(map) => order.extend(map.values().map(|&i| i as usize)),
            VertexLookup::Dense { indices, .. } if indices.len() <= self.cells.len() * 16 => {
                order.extend(indices.iter().filter(|&&i| i != u32::MAX).map(|&i| i as usize));
            }
            // Avoid scanning a mostly empty volume for a small patch.
            VertexLookup::Dense { .. } => {
                order.extend(0..self.cells.len());
                order.sort_unstable_by_key(|&i| self.cells[i].0);
            }
        }
        order
    }

    fn index(&mut self, node: Node) -> u32 {
        let next = self.cells.len() as u32;
        let index = match &mut self.lookup {
            VertexLookup::Dense { indices, counts } => {
                let [x, y, z] = node.map(|coordinate| (coordinate + 1) as usize);
                if x >= counts[0] || y >= counts[1] || z >= counts[2] {
                    unreachable!("surface vertex outside its output lattice");
                }
                // Match Node ordering so a linear scan yields the canonical mesh order.
                let value = &mut indices[(x * counts[1] + y) * counts[2] + z];
                if *value == u32::MAX {
                    *value = next;
                }
                *value
            }
            VertexLookup::Sparse(indices) => *indices.entry(node).or_insert(next),
        };
        if index == next {
            self.cells.push((node, Vertex::default()));
        }
        index
    }
}

/// Solve in the constrained directions only. The mass point supplies the underdetermined coordinates.
fn solve_qef(mut matrix: DMat3, rhs: DVec3) -> DVec3 {
    let mut vectors = DMat3::IDENTITY;
    if matrix.x_axis.y.abs() + matrix.x_axis.z.abs() + matrix.y_axis.z.abs() < 1e-10 {
        let diagonal = DVec3::new(matrix.x_axis.x, matrix.y_axis.y, matrix.z_axis.z);
        let threshold = diagonal.max_element() * 0.1;
        return DVec3::from_array(std::array::from_fn(|i| {
            if diagonal[i] >= threshold && diagonal[i] > 0.0 {
                rhs[i] / diagonal[i]
            } else {
                0.0
            }
        }));
    }
    for _ in 0..6 {
        if [(0, 1), (0, 2), (1, 2)].iter().all(|&(a, b)| matrix.col(a)[b].abs() < 1e-10) {
            break;
        }
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let off_diagonal = matrix.col(a)[b];
            if off_diagonal.abs() < 1e-10 {
                continue;
            }
            let angle = 0.5 * (2.0 * off_diagonal).atan2(matrix.col(a)[a] - matrix.col(b)[b]);
            let (sin, cos) = angle.sin_cos();
            let mut rotation = DMat3::IDENTITY;
            rotation.col_mut(a)[a] = cos;
            rotation.col_mut(a)[b] = sin;
            rotation.col_mut(b)[a] = -sin;
            rotation.col_mut(b)[b] = cos;
            matrix = rotation.transpose() * matrix * rotation;
            vectors *= rotation;
        }
    }
    let eigenvalues = DVec3::new(matrix.x_axis.x, matrix.y_axis.y, matrix.z_axis.z);
    let threshold = eigenvalues.max_element() * 0.1;
    let mut result = DVec3::ZERO;
    for i in 0..3 {
        if eigenvalues[i] >= threshold && eigenvalues[i] > 0.0 {
            let direction = vectors.col(i);
            result += direction * (direction.dot(rhs) / eigenvalues[i]);
        }
    }
    result
}

/// Extracts a closed mesh at the requested level. Finer tiles contribute their shared lattice rays and coarser
/// tiles repeat samples over their footprint. Supply neighbouring tiles from all three ray sets.
#[must_use]
pub fn contour_surface(tiles: &[&dyn TileView], dims: &LatticeDims, level: i8, epoch: u32) -> SurfaceMesh {
    contour(tiles, dims, level, epoch, None, None).expect("unbounded contour")
}

/// Extracts faces whose Hermite edge crossings lie in a part-frame region. Tiles must include a one-node halo.
#[must_use]
pub fn contour_region(
    tiles: &[&dyn TileView],
    dims: &LatticeDims,
    level: i8,
    epoch: u32,
    region: Aabb,
) -> SurfaceMesh {
    contour(tiles, dims, level, epoch, Some(region), None).expect("unbounded contour")
}

/// Extracts a regional mesh under fixed crossing-work limits. An oversized job yields no partial mesh.
#[must_use]
pub fn contour_region_bounded(
    tiles: &[&dyn TileView],
    dims: &LatticeDims,
    level: i8,
    epoch: u32,
    region: Aabb,
    max_candidates: usize,
) -> Option<SurfaceMesh> {
    contour(tiles, dims, level, epoch, Some(region), Some(max_candidates))
}

#[cfg(test)]
mod tests {
    use super::Vertices;

    #[test]
    fn lookup_order_matches_sort_for_dense_empty_and_sparse_volumes() {
        for counts in [[2, 3, 4], [40, 40, 40], [80, 80, 80]] {
            let mut vertices = Vertices::new(counts);
            assert!(vertices.ordered_indices().is_empty());
            for z in (-1..4).rev() {
                for x in -1..2 {
                    for y in (-1..3).rev() {
                        let id = vertices.index([x, y, z]);
                        assert_eq!(id, vertices.index([x, y, z]));
                    }
                }
            }
            let mut expected: Vec<_> = (0..vertices.cells.len()).collect();
            expected.sort_unstable_by_key(|&i| vertices.cells[i].0);
            assert_eq!(vertices.ordered_indices(), expected);
        }
    }
}
