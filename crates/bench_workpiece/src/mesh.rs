//! Closed triangle meshes used as stock (spec 06 6.14.8 `import_mesh`): STL and OBJ reading, the closedness
//! check, and the exact intervals of a lattice ray inside the mesh. A ray's intervals depend only on its lateral
//! position, so every resolution level and the ray oracle agree.
mod glb;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path};
use std::sync::{Arc, OnceLock};

/// Most triangles a stock mesh may have.
pub const MAX_TRIANGLES: usize = 500_000;
const MAX_LIBRARY_MESH_BYTES: u64 = 50 * 1024 * 1024;

/// Why a mesh cannot be stock.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MeshError {
    /// The file is not a readable STL or OBJ mesh.
    #[error("{0}")]
    Unreadable(String),
    /// Some edge is not shared by exactly two triangles of opposite direction.
    #[error("the mesh is not closed: {0} edges are open or shared by more than two faces")]
    NotClosed(usize),
}

fn unreadable(reason: impl Into<String>) -> MeshError {
    MeshError::Unreadable(reason.into())
}

/// The stored form of a mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshData {
    /// Vertex positions, mm. Stock meshes translate the bounding box to the origin on construction.
    pub vertices: Vec<[f64; 3]>,
    /// Vertex indices, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

impl MeshData {
    /// Reads an authored GLB or STL from the mesh library without changing its local origin.
    ///
    /// # Errors
    /// The path escapes the library, the asset is missing or exceeds limits, or decoding fails.
    pub fn from_library(root: &Path, relative: &str) -> Result<Self, String> {
        let requested = Path::new(relative);
        if relative.is_empty() || !requested.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err("expected a path relative to the mesh library".into());
        }
        let root = root.canonicalize().map_err(|error| error.to_string())?;
        let resolved = root.join(requested).canonicalize().map_err(|error| error.to_string())?;
        if !resolved.starts_with(&root) || !resolved.is_file() {
            return Err("expected a regular file inside the mesh library".into());
        }
        let file = std::fs::File::open(resolved).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        file.take(MAX_LIBRARY_MESH_BYTES + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_LIBRARY_MESH_BYTES {
            return Err("file exceeds 50 MiB".into());
        }
        match requested.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("glb") => glb::parse(&bytes),
            Some("stl") => Self::parse_surface(&bytes).map_err(|error| error.to_string()),
            _ => Err("expected a GLB or STL mesh".into()),
        }
    }

    /// Reads STL or OBJ geometry in its authored frame, including open surfaces.
    ///
    /// # Errors
    /// The mesh data cannot be decoded or exceeds the triangle limit.
    pub fn parse_surface(bytes: &[u8]) -> Result<Self, MeshError> {
        let corners = if let Some(count) = binary_stl_count(bytes) {
            binary_stl(bytes, count)?
        } else {
            let text = std::str::from_utf8(bytes).map_err(|_| unreadable("neither STL nor OBJ"))?;
            if text.trim_start().starts_with("solid") {
                text_stl(text)?
            } else {
                obj(text)?
            }
        };
        Self::from_corners(&corners)
    }

    /// Joins duplicate triangle corners while preserving their authored coordinates.
    ///
    /// # Errors
    /// The mesh exceeds the triangle limit or has non-finite coordinates.
    pub fn from_corners(corners: &[[f64; 3]]) -> Result<Self, MeshError> {
        if corners.iter().flatten().any(|coordinate| !coordinate.is_finite()) {
            return Err(unreadable("a mesh vertex is non-finite"));
        }
        weld(corners)
    }

    /// Counts edges without exactly two opposite face orientations.
    #[must_use]
    pub fn open_edge_count(&self) -> usize {
        // A closed mesh has 1.5 edges per triangle: reserve once instead of rehashing while growing.
        let mut edges: HashMap<(u32, u32), (u32, u32)> =
            HashMap::with_capacity(self.triangles.len().saturating_mul(3) / 2 + 1);
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let entry = edges.entry((a.min(b), a.max(b))).or_default();
                if a < b {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
            }
        }
        edges.values().filter(|uses| **uses != (1, 1)).count()
    }
}

/// A checked closed mesh, cheap to clone.
#[derive(Clone)]
pub struct StockMesh(Arc<Inner>);

struct Inner {
    data: MeshData,
    size: [f64; 3],
    /// Triangle lookup per ray axis, built on first use.
    grids: [OnceLock<Grid>; 3],
    collision: OnceLock<Option<crate::triangle_mesh::TriangleMesh>>,
}

/// Triangles binned by their projection on the two axes across a ray.
struct Grid {
    cells: [usize; 2],
    cell: [f64; 2],
    bins: Vec<Vec<u32>>,
}

impl std::fmt::Debug for StockMesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StockMesh({} triangles, size {:?})", self.0.data.triangles.len(), self.0.size)
    }
}

impl PartialEq for StockMesh {
    fn eq(&self, other: &Self) -> bool {
        self.0.data == other.0.data
    }
}

impl Serialize for StockMesh {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.data.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for StockMesh {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(MeshData::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl StockMesh {
    /// Reads an STL (binary or text) or OBJ file; the format is told by the content. The mesh is moved so that
    /// its bounding box starts at the origin.
    ///
    /// # Errors
    /// [`MeshError`] when the file cannot be read or the mesh is not closed.
    pub fn parse(bytes: &[u8]) -> Result<Self, MeshError> {
        Self::new(MeshData::parse_surface(bytes)?)
    }

    /// Checks closedness, orients the faces outward and moves the mesh to the origin.
    ///
    /// # Errors
    /// [`MeshError`].
    pub fn new(mut data: MeshData) -> Result<Self, MeshError> {
        if data.triangles.is_empty() || data.triangles.len() > MAX_TRIANGLES {
            return Err(unreadable(format!(
                "{} triangles; 1 to {MAX_TRIANGLES} are accepted",
                data.triangles.len()
            )));
        }
        let count = data.vertices.len();
        if data.triangles.iter().flatten().any(|&i| i as usize >= count)
            || data.vertices.iter().flatten().any(|v| !v.is_finite())
        {
            return Err(unreadable("a face names a missing or non-finite vertex"));
        }
        let open = data.open_edge_count();
        if open > 0 {
            return Err(MeshError::NotClosed(open));
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for v in &data.vertices {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        for v in &mut data.vertices {
            for k in 0..3 {
                v[k] -= min[k];
            }
        }
        let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let volume: f64 = data
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| glam::DVec3::from_array(data.vertices[i as usize]));
                a.dot(b.cross(c))
            })
            .sum();
        if size.iter().any(|s| *s <= 0.0) || volume == 0.0 {
            return Err(unreadable("the mesh encloses no volume"));
        }
        if volume < 0.0 {
            for t in &mut data.triangles {
                t.swap(1, 2);
            }
        }
        Ok(Self(Arc::new(Inner { data, size, grids: Default::default(), collision: OnceLock::new() })))
    }

    /// Vertices and triangles.
    #[must_use]
    pub fn data(&self) -> &MeshData {
        &self.0.data
    }

    /// Size of the bounding box, mm.
    #[must_use]
    pub fn size_mm(&self) -> [f64; 3] {
        self.0.size
    }

    /// The shared continuous collision index for this immutable mesh.
    pub fn collision_mesh(&self) -> Option<&crate::triangle_mesh::TriangleMesh> {
        self.0.collision.get_or_init(|| crate::triangle_mesh::TriangleMesh::new(&self.0.data)).as_ref()
    }

    /// Appends to `out` the ranges, ascending, where the ray along `axis` (0 to 2) through the lateral position
    /// `(u, v)` on the two other axes (in cyclic order after `axis`) is inside the mesh.
    pub fn ray_ranges(&self, axis: usize, u: f64, v: f64, out: &mut Vec<(f64, f64)>) {
        let (iu, iv) = ((axis + 1) % 3, (axis + 2) % 3);
        let grid = self.0.grids[axis].get_or_init(|| Grid::new(&self.0, iu, iv));
        let Some(bin) = grid.bin(u, v) else { return };
        // Inline for the typical few crossings per ray: no heap allocation per ray.
        let mut crossings: smallvec::SmallVec<[(f64, i32); 16]> = smallvec::SmallVec::new();
        for &index in &grid.bins[bin] {
            let corners = self.0.data.triangles[index as usize].map(|i| self.0.data.vertices[i as usize]);
            if let Some(crossing) = crossing(corners, [iu, iv, axis], [u, v]) {
                crossings.push(crossing);
            }
        }
        ranges_from_crossings(&mut crossings, out);
    }

    /// Intersections along an arbitrary unit direction, with parameters in millimetres.
    pub fn line_ranges(&self, origin: glam::DVec3, direction: glam::DVec3, out: &mut Vec<(f64, f64)>) {
        let (u, v) = direction.any_orthonormal_pair();
        let project = |vertex: [f64; 3]| {
            let local = glam::DVec3::from_array(vertex) - origin;
            [local.dot(u), local.dot(v), local.dot(direction)]
        };
        let mut crossings = self
            .0
            .data
            .triangles
            .iter()
            .filter_map(|triangle| {
                let corners = triangle.map(|index| project(self.0.data.vertices[index as usize]));
                crossing(corners, [0, 1, 2], [0.0, 0.0])
            })
            .collect::<Vec<_>>();
        ranges_from_crossings(&mut crossings, out);
    }
}

fn ranges_from_crossings(crossings: &mut [(f64, i32)], out: &mut Vec<(f64, f64)>) {
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    // Winding number: positive while inside, also where closed shells overlap.
    let (mut winding, mut entered) = (0, 0.0);
    for &(at, step) in crossings.iter() {
        let before = winding;
        winding += step;
        if before <= 0 && winding > 0 {
            entered = at;
        } else if before > 0 && winding <= 0 && at > entered {
            out.push((entered, at));
        }
    }
}
/// Where the ray through `p` crosses the triangle: the ray coordinate and `+1` entering, `-1` leaving.
/// `axes` are the two lateral axes then the ray axis. A ray exactly on an edge shared by two faces is counted by
/// one of them only: both evaluate the edge in the same vertex order and apply the same tie rule.
fn crossing(corners: [[f64; 3]; 3], axes: [usize; 3], p: [f64; 2]) -> Option<(f64, i32)> {
    let flat = corners.map(|c| [c[axes[0]], c[axes[1]]]);
    let area = (flat[1][0] - flat[0][0]) * (flat[2][1] - flat[0][1])
        - (flat[1][1] - flat[0][1]) * (flat[2][0] - flat[0][0]);
    if area == 0.0 {
        return None;
    }
    // Counter-clockwise in projection means the outward normal points along the ray: the ray leaves there.
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let mut weights = [0.0; 3];
    for i in 0..3 {
        let (a, b) = (flat[(i + 1) % 3], flat[(i + 2) % 3]);
        let swapped = (b[0], b[1]) < (a[0], a[1]);
        let (lo, hi) = if swapped { (b, a) } else { (a, b) };
        let canonical = (hi[0] - lo[0]) * (p[1] - lo[1]) - (hi[1] - lo[1]) * (p[0] - lo[0]);
        let value = if swapped { -canonical } else { canonical } * sign;
        // Direction of the edge in the counter-clockwise triangle.
        let (dx, dy) = ((b[0] - a[0]) * sign, (b[1] - a[1]) * sign);
        let owns_edge = dy < 0.0 || (dy == 0.0 && dx > 0.0);
        if value < 0.0 || (value == 0.0 && !owns_edge) {
            return None;
        }
        weights[i] = value;
    }
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let at = (0..3).map(|i| weights[i] * corners[i][axes[2]]).sum::<f64>() / total;
    Some((at, if area > 0.0 { -1 } else { 1 }))
}

impl Grid {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    fn new(mesh: &Inner, iu: usize, iv: usize) -> Self {
        let side = ((mesh.data.triangles.len() as f64).sqrt().ceil() as usize).clamp(1, 256);
        let cells = [side, side];
        let cell = [mesh.size[iu] / side as f64, mesh.size[iv] / side as f64];
        let mut grid = Self { cells, cell, bins: vec![Vec::new(); side * side] };
        for (index, t) in mesh.data.triangles.iter().enumerate() {
            let corners = t.map(|i| mesh.data.vertices[i as usize]);
            let span = |axis: usize, k: usize| {
                let values = corners.map(|c| c[axis]);
                let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                (grid.column(lo, k), grid.column(hi, k))
            };
            let ((u0, u1), (v0, v1)) = (span(iu, 0), span(iv, 1));
            for v in v0..=v1 {
                for u in u0..=u1 {
                    grid.bins[v * side + u].push(index as u32);
                }
            }
        }
        grid
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn column(&self, at: f64, k: usize) -> usize {
        ((at / self.cell[k]).floor().max(0.0) as usize).min(self.cells[k] - 1)
    }

    /// The bin of a lateral position, or `None` outside the mesh's bounding box.
    #[allow(clippy::cast_precision_loss)]
    fn bin(&self, u: f64, v: f64) -> Option<usize> {
        let inside = |at: f64, k: usize| at >= 0.0 && at <= self.cell[k] * self.cells[k] as f64;
        (inside(u, 0) && inside(v, 1)).then(|| self.column(v, 1) * self.cells[0] + self.column(u, 0))
    }
}

/// Merges identical corner positions into shared vertices and drops faces with a repeated vertex.
fn weld(corners: &[[f64; 3]]) -> Result<MeshData, MeshError> {
    if corners.len() / 3 > MAX_TRIANGLES {
        return Err(unreadable(format!("more than {MAX_TRIANGLES} triangles")));
    }
    // A closed mesh shares each vertex among about six corners: reserve to avoid repeated rehashing.
    let mut seen: HashMap<[u64; 3], u32> = HashMap::with_capacity(corners.len() / 6 + 1);
    let mut data = MeshData { vertices: Vec::new(), triangles: Vec::new() };
    for face in corners.chunks_exact(3) {
        let mut t = [0_u32; 3];
        for (slot, corner) in t.iter_mut().zip(face) {
            // Adding zero turns -0.0 into 0.0, so both weld.
            let key = corner.map(|v| (v + 0.0).to_bits());
            let next = u32::try_from(data.vertices.len()).map_err(|_| unreadable("too many vertices"))?;
            *slot = *seen.entry(key).or_insert_with(|| {
                data.vertices.push(*corner);
                next
            });
        }
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            data.triangles.push(t);
        }
    }
    Ok(data)
}

/// The triangle count when the bytes are a binary STL (84 byte head plus 50 bytes per triangle).
fn binary_stl_count(bytes: &[u8]) -> Option<usize> {
    let count = u32::from_le_bytes(bytes.get(80..84)?.try_into().ok()?) as usize;
    (count.checked_mul(50)?.checked_add(84)? == bytes.len()).then_some(count)
}

fn binary_stl(bytes: &[u8], count: usize) -> Result<Vec<[f64; 3]>, MeshError> {
    if count > MAX_TRIANGLES {
        return Err(unreadable(format!("more than {MAX_TRIANGLES} triangles")));
    }
    let mut corners = Vec::with_capacity(count * 3);
    for record in bytes[84..].chunks_exact(50) {
        for vertex in record[12..48].chunks_exact(12) {
            let at = |k: usize| {
                f64::from(f32::from_le_bytes([vertex[k], vertex[k + 1], vertex[k + 2], vertex[k + 3]]))
            };
            corners.push([at(0), at(4), at(8)]);
        }
    }
    Ok(corners)
}

fn numbers<'a>(words: impl Iterator<Item = &'a str>) -> Result<[f64; 3], MeshError> {
    let mut values = words.map(str::parse::<f64>);
    let mut out = [0.0; 3];
    for slot in &mut out {
        *slot = values.next().and_then(Result::ok).ok_or_else(|| unreadable("a vertex needs 3 numbers"))?;
    }
    Ok(out)
}

fn text_stl(text: &str) -> Result<Vec<[f64; 3]>, MeshError> {
    let mut corners = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() == Some("vertex") {
            corners.push(numbers(words)?);
            if corners.len() > MAX_TRIANGLES * 3 {
                return Err(unreadable(format!("more than {MAX_TRIANGLES} triangles")));
            }
        }
    }
    if corners.is_empty() || corners.len() % 3 != 0 {
        return Err(unreadable("the text STL does not hold whole triangles"));
    }
    Ok(corners)
}

/// OBJ `v` and `f` lines; faces with more than three corners are split as a fan.
fn obj(text: &str) -> Result<Vec<[f64; 3]>, MeshError> {
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut corners = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => vertices.push(numbers(words)?),
            Some("f") => {
                let face = words
                    .map(|word| {
                        let first = word.split('/').next().unwrap_or_default();
                        let index: i64 =
                            first.parse().map_err(|_| unreadable("a face index is not a number"))?;
                        // Positive indices count from 1, negative ones from the latest vertex.
                        let at = if index > 0 {
                            index - 1
                        } else {
                            i64::try_from(vertices.len()).unwrap_or(0) + index
                        };
                        usize::try_from(at)
                            .ok()
                            .and_then(|at| vertices.get(at))
                            .copied()
                            .ok_or_else(|| unreadable("a face names a missing vertex"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                for k in 2..face.len() {
                    corners.extend([face[0], face[k - 1], face[k]]);
                }
                if corners.len() > MAX_TRIANGLES * 3 {
                    return Err(unreadable(format!("more than {MAX_TRIANGLES} triangles")));
                }
            }
            _ => {}
        }
    }
    if corners.is_empty() {
        return Err(unreadable("neither STL nor OBJ: no faces found"));
    }
    Ok(corners)
}
