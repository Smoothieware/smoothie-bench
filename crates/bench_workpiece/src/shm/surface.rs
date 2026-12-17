//! Heightfields (`SBHF`, spec 04 4.23.3) and surface meshes (`SBMS`, 4.23.4) extracted from Z-set tile views.
//!
//! M3 meshes are 2.5D: the top surface of the Z set (one vertex per ray), optionally closed with the bottom
//! surface and boundary walls for a watertight export. Undercuts that only the X and Y sets see are not meshed
//! yet (recorded in `docs/m3-report.md`); the heightfield path is exact for everything a 3-axis mill makes.
use crate::error::WorkpieceError;
use crate::tile::TileView;
use crate::types::{Axis, TileId};

/// Heightfield magic.
pub const SBHF_MAGIC: [u8; 4] = *b"SBHF";
/// Mesh magic.
pub const SBMS_MAGIC: [u8; 4] = *b"SBMS";
/// Format version of both.
pub const SURFACE_VERSION: u8 = 2;

/// A heightfield over a rectangle of Z rays.
#[derive(Clone, Debug, PartialEq)]
pub struct Heightfield {
    /// Samples along X.
    pub width: u32,
    /// Samples along Y.
    pub height: u32,
    /// Output level.
    pub level: i8,
    /// Epoch.
    pub epoch: u32,
    /// Highest source tile version.
    pub version: u64,
    /// Sample spacing, mm.
    pub pitch_mm: f64,
    /// `PartFrame` X of sample (0, 0).
    pub origin_x_mm: f64,
    /// `PartFrame` Y of sample (0, 0).
    pub origin_y_mm: f64,
    /// Absolute top Z per sample (NaN = no material or absent ray), row-major, y outer.
    pub top: Vec<f32>,
    /// Absolute bottom Z per sample.
    pub bottom: Vec<f32>,
    /// Material of the top interval (0 = none).
    pub material: Vec<u8>,
    /// Some source tiles were coarser than the output level (their rays were repeated, flag bit 2).
    pub upsampled: bool,
}

/// The rectangle of Z rays a heightfield covers, in ray indices of the output level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeightfieldRegion {
    /// First ray index along X.
    pub a0: u32,
    /// First ray index along Y.
    pub b0: u32,
    /// Samples along X.
    pub width: u32,
    /// Samples along Y.
    pub height: u32,
    /// Output level (spec 12: source tiles of other levels are resampled to it).
    pub level: i8,
    /// Pitch of the output level, mm.
    pub pitch_mm: f64,
    /// Lattice origin, `PartFrame` mm.
    pub origin: [f64; 3],
}

/// Builds a heightfield at the region's level from the Z-set tiles that cover `region` (tiles may be given in
/// any order; tiles of other sets are ignored; a ray with no stored tile has no material). A coarser source
/// tile fills the `2^d x 2^d` output samples at and above each of its rays (nearest at or below, flag
/// `upsampled`); finer source rays reduce into the sample at or below them by highest top and lowest bottom.
#[must_use]
pub fn build_heightfield(tiles: &[&dyn TileView], region: &HeightfieldRegion, epoch: u32) -> Heightfield {
    let samples = (region.width * region.height) as usize;
    let mut hf = Heightfield {
        width: region.width,
        height: region.height,
        level: region.level,
        upsampled: false,
        epoch,
        version: 0,
        pitch_mm: region.pitch_mm,
        origin_x_mm: region.origin[0] + f64::from(region.a0) * region.pitch_mm,
        origin_y_mm: region.origin[1] + f64::from(region.b0) * region.pitch_mm,
        top: vec![f32::NAN; samples],
        bottom: vec![f32::NAN; samples],
        material: vec![0; samples],
    };
    let z0 = region.origin[2];
    for view in tiles {
        let id: TileId = view.id();
        if id.axis != Axis::Z {
            continue;
        }
        let delta = i32::from(id.level) - i32::from(region.level);
        // Invalid persisted input cannot induce an oversized shift.
        if delta.unsigned_abs() > 30 {
            continue;
        }
        let edge = u32::from(view.edge());
        let (ra0, ra1) = (u64::from(region.a0), u64::from(region.a0) + u64::from(region.width));
        let (rb0, rb1) = (u64::from(region.b0), u64::from(region.b0) + u64::from(region.height));
        let mut used = false;
        for j in 0..edge {
            let b = u64::from(id.v as u32 * edge + j);
            for i in 0..edge {
                let a = u64::from(id.u as u32 * edge + i);
                // Output samples [oa0, oa1) x [ob0, ob1) this source ray covers.
                let ((oa0, oa1), (ob0, ob1)) = if delta >= 0 {
                    let span = 1u64 << delta;
                    ((a * span, a * span + span), (b * span, b * span + span))
                } else {
                    let shift = (-delta) as u32;
                    ((a >> shift, (a >> shift) + 1), (b >> shift, (b >> shift) + 1))
                };
                let (oa0, oa1, ob0, ob1) = (oa0.max(ra0), oa1.min(ra1), ob0.max(rb0), ob1.min(rb1));
                if oa0 >= oa1 || ob0 >= ob1 {
                    continue;
                }
                let Some(ray) = view.ray((j * edge + i) as usize) else { continue };
                used = true;
                let (Some(first), Some(last)) = (ray.first(), ray.last()) else { continue };
                let top = (z0 + f64::from(last.hi)) as f32;
                let bottom = (z0 + f64::from(first.lo)) as f32;
                for ob in ob0..ob1 {
                    for oa in oa0..oa1 {
                        let at = ((ob - rb0) * u64::from(region.width) + (oa - ra0)) as usize;
                        if hf.top[at].is_nan() || top > hf.top[at] {
                            hf.top[at] = top;
                            hf.material[at] = last.material;
                        }
                        if hf.bottom[at].is_nan() || bottom < hf.bottom[at] {
                            hf.bottom[at] = bottom;
                        }
                    }
                }
            }
        }
        if used {
            hf.version = hf.version.max(view.version());
            hf.upsampled |= delta > 0;
        }
    }
    hf
}

impl Heightfield {
    /// The `SBHF` bytes (with the bottom and material layers).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let n = self.top.len();
        let mut out = Vec::with_capacity(64 + n * 9);
        out.extend_from_slice(&SBHF_MAGIC);
        out.extend_from_slice(&[
            SURFACE_VERSION,
            0b011 | (u8::from(self.upsampled) << 2),
            self.level as u8,
            0,
        ]);
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&self.version.to_le_bytes());
        for v in [self.pitch_mm, self.origin_x_mm, self.origin_y_mm] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&[0; 8]);
        for v in self.top.iter().chain(&self.bottom) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.material);
        out
    }

    /// Decodes `SBHF` bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, WorkpieceError> {
        let corrupt = || WorkpieceError::FileCorrupt("heightfield truncated".into());
        if bytes.get(0..4) != Some(&SBHF_MAGIC[..]) {
            return Err(WorkpieceError::FileCorrupt("not an SBHF heightfield".into()));
        }
        if bytes.len() < 64 {
            return Err(corrupt());
        }
        if bytes[4] != SURFACE_VERSION {
            return Err(WorkpieceError::VersionUnsupported(format!("SBHF version {}", bytes[4])));
        }
        let u32_at =
            |at: usize| bytes.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap_or_default()));
        let f64_at =
            |at: usize| bytes.get(at..at + 8).map(|s| f64::from_le_bytes(s.try_into().unwrap_or_default()));
        let (flags, width, height) =
            (bytes[5], u32_at(8).ok_or_else(corrupt)?, u32_at(12).ok_or_else(corrupt)?);
        // The top layer is always present, so a sample count beyond the byte length is corrupt (and the
        // product cannot overflow).
        let n = (width as usize).saturating_mul(height as usize);
        if n > bytes.len() {
            return Err(corrupt());
        }
        let floats = |start: usize| -> Result<Vec<f32>, WorkpieceError> {
            let slice = bytes.get(start..start + 4 * n).ok_or_else(corrupt)?;
            Ok(slice.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
        };
        let top = floats(64)?;
        let mut at = 64 + 4 * n;
        let bottom = if flags & 2 != 0 {
            at += 4 * n;
            floats(64 + 4 * n)?
        } else {
            vec![f32::NAN; n]
        };
        let material =
            if flags & 1 != 0 { bytes.get(at..at + n).ok_or_else(corrupt)?.to_vec() } else { vec![0; n] };
        Ok(Self {
            width,
            height,
            level: bytes[6] as i8,
            epoch: u32_at(16).ok_or_else(corrupt)?,
            version: bytes.get(24..32).map_or(0, |s| u64::from_le_bytes(s.try_into().unwrap_or_default())),
            pitch_mm: f64_at(32).ok_or_else(corrupt)?,
            origin_x_mm: f64_at(40).ok_or_else(corrupt)?,
            origin_y_mm: f64_at(48).ok_or_else(corrupt)?,
            top,
            bottom,
            material,
            upsampled: flags & 4 != 0,
        })
    }
}

/// A triangle mesh with positions relative to `origin`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceMesh {
    /// Origin, `PartFrame` mm.
    pub origin: [f64; 3],
    /// Positions (relative to the origin).
    pub positions: Vec<[f32; 3]>,
    /// Unit normals.
    pub normals: Vec<[f32; 3]>,
    /// Material per vertex.
    pub material: Vec<u8>,
    /// Optional tag per vertex.
    pub tags: Vec<u8>,
    /// Finest level of the source tiles.
    pub level: i8,
    /// Coarser source rays were repeated on the output lattice.
    pub upsampled: bool,
    /// Edges using the midpoint because another ray set lacked a matching interval endpoint.
    pub cross_set_disagreements: u64,
    /// Triangle indices (counter-clockwise seen from outside).
    pub indices: Vec<u32>,
    /// Epoch.
    pub epoch: u32,
    /// Highest source version.
    pub version: u64,
}

/// One wall of a column: neighbour offset, its two top corners, outward normal.
type Wall = ((i64, i64), [[f32; 2]; 2], [f32; 3]);

fn push_quad(mesh: &mut SurfaceMesh, corners: [[f32; 3]; 4], normal: [f32; 3], material: u8) {
    let base = mesh.positions.len() as u32;
    for c in corners {
        mesh.positions.push(c);
        mesh.normals.push(normal);
        mesh.material.push(material);
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn triangle_normal(p: [[f32; 3]; 3]) -> [f32; 3] {
    let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 0.0 {
        [n[0] / len, n[1] / len, n[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Meshes a heightfield as columns: every sample is a `pitch x pitch` prism from its bottom to its top,
/// centred on the ray, with walls only where the neighbour is lower (or empty). With `closed` the bottoms are
/// emitted too and the mesh is watertight. Exact in Z, stair-stepped by one pitch laterally.
#[must_use]
pub fn heightfield_mesh(hf: &Heightfield, closed: bool) -> SurfaceMesh {
    let mut mesh = SurfaceMesh {
        origin: [hf.origin_x_mm, hf.origin_y_mm, 0.0],
        epoch: hf.epoch,
        version: hf.version,
        level: hf.level,
        ..SurfaceMesh::default()
    };
    let pitch = hf.pitch_mm as f32;
    let half = pitch / 2.0;
    let (w, hgt) = (i64::from(hf.width), i64::from(hf.height));
    let sample = |i: i64, j: i64| -> Option<(f32, f32, u8)> {
        if i < 0 || j < 0 || i >= w || j >= hgt {
            return None;
        }
        let at = (j * w + i) as usize;
        (!hf.top[at].is_nan()).then(|| (hf.top[at], hf.bottom[at], hf.material[at]))
    };
    for j in 0..hgt {
        for i in 0..w {
            let Some((top, bottom, material)) = sample(i, j) else { continue };
            let (x, y) = (i as f32 * pitch, j as f32 * pitch);
            let (x0, x1, y0, y1) = (x - half, x + half, y - half, y + half);
            push_quad(
                &mut mesh,
                [[x0, y0, top], [x1, y0, top], [x1, y1, top], [x0, y1, top]],
                [0.0, 0.0, 1.0],
                material,
            );
            if closed {
                push_quad(
                    &mut mesh,
                    [[x0, y0, bottom], [x0, y1, bottom], [x1, y1, bottom], [x1, y0, bottom]],
                    [0.0, 0.0, -1.0],
                    material,
                );
            }
            // Walls: from this column's top down to the neighbour's top (or this column's bottom).
            let walls: [Wall; 4] = [
                ((1, 0), [[x1, y0], [x1, y1]], [1.0, 0.0, 0.0]),
                ((-1, 0), [[x0, y1], [x0, y0]], [-1.0, 0.0, 0.0]),
                ((0, 1), [[x1, y1], [x0, y1]], [0.0, 1.0, 0.0]),
                ((0, -1), [[x0, y0], [x1, y0]], [0.0, -1.0, 0.0]),
            ];
            for ((di, dj), [s, e], normal) in walls {
                let low = match sample(i + di, j + dj) {
                    Some((other_top, other_bottom, _)) if closed => {
                        // Closed meshes: walls cover where this column sticks out above or below the neighbour.
                        if other_top < top {
                            let lo = other_top.max(bottom);
                            push_quad(
                                &mut mesh,
                                [[s[0], s[1], lo], [e[0], e[1], lo], [e[0], e[1], top], [s[0], s[1], top]],
                                normal,
                                material,
                            );
                        }
                        if other_bottom > bottom {
                            let hi = other_bottom.min(top);
                            push_quad(
                                &mut mesh,
                                [
                                    [s[0], s[1], bottom],
                                    [e[0], e[1], bottom],
                                    [e[0], e[1], hi],
                                    [s[0], s[1], hi],
                                ],
                                normal,
                                material,
                            );
                        }
                        continue;
                    }
                    Some((other_top, _, _)) => other_top,
                    None => bottom,
                };
                if low < top {
                    push_quad(
                        &mut mesh,
                        [[s[0], s[1], low], [e[0], e[1], low], [e[0], e[1], top], [s[0], s[1], top]],
                        normal,
                        material,
                    );
                }
            }
        }
    }
    debug_assert!(mesh.indices.chunks(3).all(|t| {
        let n = triangle_normal([
            mesh.positions[t[0] as usize],
            mesh.positions[t[1] as usize],
            mesh.positions[t[2] as usize],
        ]);
        n.iter().all(|c| c.is_finite())
    }));
    mesh
}

impl SurfaceMesh {
    /// The `SBMS` bytes (normals and material; `u32` indices when more than 65535 vertices).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let wide = self.positions.len() > usize::from(u16::MAX);
        let has_tags = !self.tags.is_empty();
        let flags = 0b011 | u8::from(wide) << 2 | u8::from(has_tags) << 3 | u8::from(self.upsampled) << 4;
        let mut out = Vec::with_capacity(64 + self.positions.len() * 16 + self.indices.len() * 4);
        out.extend_from_slice(&SBMS_MAGIC);
        out.extend_from_slice(&[SURFACE_VERSION, flags, self.level as u8, 0]);
        out.extend_from_slice(&(self.positions.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.indices.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&self.version.to_le_bytes());
        for v in self.origin {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&[0; 8]);
        for p in &self.positions {
            for c in p {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        for n in &self.normals {
            for c in n {
                out.push(((c.clamp(-1.0, 1.0) * 127.0).round() as i8) as u8);
            }
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out.extend_from_slice(&self.material);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        if has_tags {
            out.extend_from_slice(&self.tags);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        for &i in &self.indices {
            if wide {
                out.extend_from_slice(&i.to_le_bytes());
            } else {
                out.extend_from_slice(&(i as u16).to_le_bytes());
            }
        }
        out
    }

    /// Enclosed volume by the divergence theorem, mm^3 (meaningful for closed meshes).
    #[must_use]
    pub fn volume(&self) -> f64 {
        self.indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize].map(f64::from));
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }
}
