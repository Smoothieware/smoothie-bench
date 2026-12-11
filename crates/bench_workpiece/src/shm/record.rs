//! `SBTL` tile records, format version 2 (spec 04 4.23.1): the store layout, the HTTP payload and the UI
//! decoder input. All fields little-endian. The encoder takes any `TileView`; the decoder returns a
//! `TileRecord`, itself a `TileView`, so surfaces and exports run over records exactly as over engine tiles.
use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::tile::{TileHull, TileView};
use crate::types::{tile_edge, Axis, Interval, TileId};

/// Record magic.
pub const SBTL_MAGIC: [u8; 4] = *b"SBTL";
/// Format version written and accepted.
pub const SBTL_VERSION: u8 = 2;
/// Header length.
pub const HEADER_LEN: usize = 80;
/// Flag: every present ray has the same content.
pub const FLAG_UNIFORM: u8 = 1;
/// Flag: a present bitmap follows the header.
pub const FLAG_HAS_ABSENT: u8 = 2;
/// Flag: intervals are in the 8-byte `f16` wire form.
pub const FLAG_F16: u8 = 4;

/// Where a tile sits, for the record header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordGeometry {
    /// Pitch of the tile's level, mm.
    pub pitch_mm: f64,
    /// `PartFrame` coordinate of the tile's ray (0, 0) along the first plane axis.
    pub origin_u_mm: f64,
    /// Same along the second plane axis.
    pub origin_v_mm: f64,
    /// `PartFrame` coordinate of the lattice origin along the ray axis.
    pub ray_origin_mm: f64,
}

impl RecordGeometry {
    /// The geometry of `id` in a lattice.
    #[must_use]
    pub fn of(dims: &crate::lattice::LatticeDims, id: TileId) -> Self {
        let edge = u32::from(tile_edge(id.level));
        let (u, v) = dims.ray_position(id.axis, id.level, id.u as u32 * edge, id.v as u32 * edge);
        Self {
            pitch_mm: dims.pitch_at(id.level),
            origin_u_mm: u,
            origin_v_mm: v,
            ray_origin_mm: dims.origin_along(id.axis),
        }
    }
}

/// Decoded header fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordHeader {
    /// Flags.
    pub flags: u8,
    /// Tile id.
    pub id: TileId,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Body length.
    pub body_len: u32,
    /// Tile version.
    pub version: u64,
    /// Ray counts.
    pub rays: (u16, u16),
    /// Geometry.
    pub geometry: RecordGeometry,
    /// Hull.
    pub hull: TileHull,
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn pad4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

struct EmptyTile {
    id: TileId,
    version: u64,
    ray_counts: (u32, u32),
}

impl TileView for EmptyTile {
    fn id(&self) -> TileId {
        self.id
    }

    fn version(&self) -> u64 {
        self.version
    }

    fn ray(&self, index: usize) -> Option<&[Interval]> {
        let (a, b) = LatticeDims::ray_of_tile(&self.id, index);
        let (width, height) = self.ray_counts;
        (a < width && b < height).then_some(&[])
    }

    fn hull(&self) -> TileHull {
        TileHull::EMPTY
    }
}

/// Encodes a confirmed empty tile inside the lattice, including absent rays at the lattice edge.
pub fn encode_empty_record(dims: &LatticeDims, id: TileId, epoch: u32, version: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let view = EmptyTile { id, version, ray_counts: dims.ray_counts(id.axis, id.level) };
    encode_record(&view, &RecordGeometry::of(dims, id), epoch, &mut out);
    out
}

/// Encodes `view` as an `SBTL` record appended to `out` (no store padding).
pub fn encode_record(view: &dyn TileView, geometry: &RecordGeometry, epoch: u32, out: &mut Vec<u8>) {
    let id = view.id();
    let edge = usize::from(view.edge());
    let count = edge * edge;
    let rays: Vec<Option<&[Interval]>> = (0..count).map(|i| view.ray(i)).collect();
    let has_absent = rays.iter().any(Option::is_none);
    let first = rays.iter().flatten().next().copied().unwrap_or(&[]);
    let uniform = first.len() <= 1
        && rays
            .iter()
            .flatten()
            .all(|r| r.len() == first.len() && r.iter().zip(first).all(|(a, b)| a.bits_eq(b)));
    let hull = view.hull();
    let start = out.len();
    out.extend_from_slice(&SBTL_MAGIC);
    out.push(SBTL_VERSION);
    out.push(if uniform { FLAG_UNIFORM } else { 0 } | if has_absent { FLAG_HAS_ABSENT } else { 0 });
    out.push(id.axis.wire());
    out.push(id.level as u8);
    put_u32(out, epoch);
    put_u32(out, 0); // body_len, patched below
    out.extend_from_slice(&view.version().to_le_bytes());
    for n in [id.u, id.v, id.w] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&(edge as u16).to_le_bytes());
    out.extend_from_slice(&(edge as u16).to_le_bytes());
    for value in [geometry.pitch_mm, geometry.origin_u_mm, geometry.origin_v_mm, geometry.ray_origin_mm] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&hull.min.to_le_bytes());
    out.extend_from_slice(&hull.max.to_le_bytes());
    debug_assert_eq!(out.len() - start, HEADER_LEN);
    if has_absent {
        let mut bitmap = vec![0u8; count.div_ceil(8)];
        for (i, ray) in rays.iter().enumerate() {
            if ray.is_some() {
                bitmap[i / 8] |= 1 << (i % 8);
            }
        }
        out.extend_from_slice(&bitmap);
        pad4(out);
    }
    if uniform {
        put_u32(out, first.len() as u32);
        for iv in first {
            out.extend_from_slice(&iv.to_bytes());
        }
    } else {
        let mut total = 0u32;
        put_u32(out, 0);
        for ray in &rays {
            total += ray.map_or(0, |r| r.len() as u32);
            put_u32(out, total);
        }
        for ray in rays.iter().flatten() {
            for iv in *ray {
                out.extend_from_slice(&iv.to_bytes());
            }
        }
    }
    let body_len = (out.len() - start - HEADER_LEN) as u32;
    out[start + 12..start + 16].copy_from_slice(&body_len.to_le_bytes());
}

/// A decoded record.
#[derive(Clone, Debug, PartialEq)]
pub struct TileRecord {
    /// Header.
    pub header: RecordHeader,
    present: Option<Vec<bool>>,
    /// Prefix offsets (dense) or `[0, count]` (uniform).
    offsets: Vec<u32>,
    intervals: Vec<Interval>,
}

fn take<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], WorkpieceError> {
    bytes
        .get(at..at + N)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| WorkpieceError::FileCorrupt(format!("record truncated at byte {at}")))
}

/// Decodes the header of a record.
pub fn decode_header(bytes: &[u8]) -> Result<RecordHeader, WorkpieceError> {
    take::<HEADER_LEN>(bytes, 0)?;
    if take::<4>(bytes, 0)? != SBTL_MAGIC {
        return Err(WorkpieceError::FileCorrupt("not an SBTL record".into()));
    }
    if bytes[4] != SBTL_VERSION {
        return Err(WorkpieceError::VersionUnsupported(format!("SBTL version {}", bytes[4])));
    }
    let axis =
        Axis::from_wire(bytes[6]).ok_or_else(|| WorkpieceError::FileCorrupt(format!("axis {}", bytes[6])))?;
    let i32_at = |at| take::<4>(bytes, at).map(i32::from_le_bytes);
    let f64_at = |at| take::<8>(bytes, at).map(f64::from_le_bytes);
    let f32_at = |at| take::<4>(bytes, at).map(f32::from_le_bytes);
    let id = TileId { axis, level: bytes[7] as i8, u: i32_at(24)?, v: i32_at(28)?, w: i32_at(32)? };
    Ok(RecordHeader {
        flags: bytes[5],
        id,
        epoch: u32::from_le_bytes(take(bytes, 8)?),
        body_len: u32::from_le_bytes(take(bytes, 12)?),
        version: u64::from_le_bytes(take(bytes, 16)?),
        rays: (u16::from_le_bytes(take(bytes, 36)?), u16::from_le_bytes(take(bytes, 38)?)),
        geometry: RecordGeometry {
            pitch_mm: f64_at(40)?,
            origin_u_mm: f64_at(48)?,
            origin_v_mm: f64_at(56)?,
            ray_origin_mm: f64_at(64)?,
        },
        hull: TileHull { min: f32_at(72)?, max: f32_at(76)? },
    })
}

/// Decodes a full record (default 12-byte intervals only).
pub fn decode_record(bytes: &[u8]) -> Result<TileRecord, WorkpieceError> {
    let header = decode_header(bytes)?;
    if header.flags & FLAG_F16 != 0 {
        return Err(WorkpieceError::VersionUnsupported(
            "f16 intervals are a wire form; decode them in the client".into(),
        ));
    }
    let end = HEADER_LEN + header.body_len as usize;
    if bytes.len() < end {
        return Err(WorkpieceError::FileCorrupt("record body truncated".into()));
    }
    let count = usize::from(header.rays.0) * usize::from(header.rays.1);
    let mut at = HEADER_LEN;
    let present = if header.flags & FLAG_HAS_ABSENT != 0 {
        let bitmap = bytes
            .get(at..at + count.div_ceil(8))
            .ok_or_else(|| WorkpieceError::FileCorrupt("bitmap".into()))?;
        at += count.div_ceil(8).next_multiple_of(4);
        Some((0..count).map(|i| bitmap[i / 8] & (1 << (i % 8)) != 0).collect())
    } else {
        None
    };
    let u32_at = |at: usize| take::<4>(bytes, at).map(u32::from_le_bytes);
    let offsets: Vec<u32> = if header.flags & FLAG_UNIFORM != 0 {
        let n = u32_at(at)?;
        at += 4;
        vec![0, n]
    } else {
        let offsets = (0..=count).map(|i| u32_at(at + 4 * i)).collect::<Result<Vec<_>, _>>()?;
        at += 4 * (count + 1);
        offsets
    };
    let total = *offsets.last().unwrap_or(&0) as usize;
    if at + total * 12 > end || offsets.windows(2).any(|w| w[1] < w[0]) {
        return Err(WorkpieceError::FileCorrupt("record offsets exceed the body".into()));
    }
    let intervals = (0..total)
        .map(|i| take::<12>(bytes, at + 12 * i).map(|b| Interval::from_bytes(&b)))
        .collect::<Result<_, _>>()?;
    Ok(TileRecord { header, present, offsets, intervals })
}

impl TileView for TileRecord {
    fn id(&self) -> TileId {
        self.header.id
    }

    fn version(&self) -> u64 {
        self.header.version
    }

    fn edge(&self) -> u16 {
        self.header.rays.0
    }

    fn ray(&self, index: usize) -> Option<&[Interval]> {
        if let Some(present) = &self.present {
            if !present.get(index).copied().unwrap_or(false) {
                return None;
            }
        }
        if self.header.flags & FLAG_UNIFORM != 0 {
            return Some(&self.intervals);
        }
        let (a, b) = (*self.offsets.get(index)? as usize, *self.offsets.get(index + 1)? as usize);
        self.intervals.get(a..b)
    }

    fn hull(&self) -> TileHull {
        self.header.hull
    }
}

/// Converts a default record to the 8-byte `f16` wire form (display only; offsets from `hull_lo`).
pub fn to_f16_wire(bytes: &[u8]) -> Result<Vec<u8>, WorkpieceError> {
    let record = decode_record(bytes)?;
    let header = record.header;
    let interval_start = HEADER_LEN + header.body_len as usize - record.intervals.len() * 12;
    let mut out = bytes[..interval_start].to_vec();
    out[5] |= FLAG_F16;
    let base = if header.hull.min.is_finite() { header.hull.min } else { 0.0 };
    for iv in &record.intervals {
        out.extend_from_slice(&half::f16::from_f32(iv.lo - base).to_le_bytes());
        out.extend_from_slice(&half::f16::from_f32(iv.hi - base).to_le_bytes());
        out.extend_from_slice(&[iv.material, iv.tag, iv.flags, 0]);
    }
    let body_len = (out.len() - HEADER_LEN) as u32;
    out[12..16].copy_from_slice(&body_len.to_le_bytes());
    Ok(out)
}
