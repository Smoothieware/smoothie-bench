//! Dose-layer `SBTL` records (spec 04 4.23.1, axis 3): the same 80-byte header as the set tiles with
//! `rays_u x rays_v` cells, then either one `f32` (flag `uniform`, every cell equal) or `rays_u * rays_v` `f32`
//! doses in J/mm² (`v` outer, `u` inner). `origin_u_mm`/`origin_v_mm` are the centre of the tile's cell (0, 0),
//! `ray_origin_mm` is 0, `w` is 0 and the hull is the smallest and largest dose.
use super::record::{FLAG_UNIFORM, HEADER_LEN, SBTL_MAGIC, SBTL_VERSION};
use crate::error::WorkpieceError;
use crate::layers::{DoseLayer, LayerKind, LayerTileId, DOSE_TILE_EDGE};

/// A decoded dose record.
#[derive(Clone, Debug, PartialEq)]
pub struct DoseRecord {
    /// Tile.
    pub id: LayerTileId,
    /// Tile version.
    pub version: u64,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Cell size, mm.
    pub pitch_mm: f64,
    /// Centre of cell (0, 0) of the tile, part frame XY.
    pub origin_mm: (f64, f64),
    /// Doses, J/mm², `DOSE_TILE_EDGE²` cells.
    pub cells: Vec<f32>,
}

/// Encodes the dose tile `id` of `layer` (an untouched tile encodes as uniform zero).
pub fn encode_dose_record(layer: &DoseLayer, id: LayerTileId, epoch: u32, out: &mut Vec<u8>) {
    let edge = DOSE_TILE_EDGE;
    let count = (edge * edge) as usize;
    let tile = layer.tiles.get(&(id.u, id.v));
    let zeros;
    let cells: &[f32] = if let Some(t) = tile {
        &t.cells[..]
    } else {
        zeros = vec![0.0_f32; count];
        &zeros
    };
    let version = tile.map_or(0, |t| t.version);
    let uniform = cells.iter().all(|d| d.to_bits() == cells[0].to_bits());
    let (lo, hi) = cells.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), d| (a.min(*d), b.max(*d)));
    let start = out.len();
    out.extend_from_slice(&SBTL_MAGIC);
    out.push(SBTL_VERSION);
    out.push(if uniform { FLAG_UNIFORM } else { 0 });
    out.push(LayerKind::Dose.wire());
    out.push(0);
    out.extend_from_slice(&epoch.to_le_bytes());
    let body_len = if uniform { 4 } else { count * 4 };
    out.extend_from_slice(&(body_len as u32).to_le_bytes());
    out.extend_from_slice(&version.to_le_bytes());
    for n in [id.u, id.v, 0] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&(edge as u16).to_le_bytes());
    out.extend_from_slice(&(edge as u16).to_le_bytes());
    let p = layer.pitch_mm;
    let ox = layer.origin.x + (f64::from(id.u) * f64::from(edge) + 0.5) * p;
    let oy = layer.origin.y + (f64::from(id.v) * f64::from(edge) + 0.5) * p;
    for value in [p, ox, oy, 0.0] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&lo.to_le_bytes());
    out.extend_from_slice(&hi.to_le_bytes());
    debug_assert_eq!(out.len() - start, HEADER_LEN);
    if uniform {
        out.extend_from_slice(&cells[0].to_le_bytes());
    } else {
        for d in cells {
            out.extend_from_slice(&d.to_le_bytes());
        }
    }
}

fn take<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], WorkpieceError> {
    bytes
        .get(at..at + N)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| WorkpieceError::FileCorrupt(format!("dose record truncated at byte {at}")))
}

/// Decodes a dose record (`WP_FILE_CORRUPT`, `WP_VERSION_UNSUPPORTED`).
pub fn decode_dose_record(bytes: &[u8]) -> Result<DoseRecord, WorkpieceError> {
    if take::<4>(bytes, 0)? != SBTL_MAGIC {
        return Err(WorkpieceError::FileCorrupt("not an SBTL record".into()));
    }
    let [version, flags, axis, _level] = take::<4>(bytes, 4)?;
    if version != SBTL_VERSION {
        return Err(WorkpieceError::VersionUnsupported(format!("SBTL format version {version}")));
    }
    if axis != LayerKind::Dose.wire() {
        return Err(WorkpieceError::FileCorrupt(format!("axis {axis} is not the dose layer")));
    }
    let f64_at = |at| take::<8>(bytes, at).map(f64::from_le_bytes);
    let i32_at = |at| take::<4>(bytes, at).map(i32::from_le_bytes);
    let rays_u = u16::from_le_bytes(take::<2>(bytes, 36)?);
    let rays_v = u16::from_le_bytes(take::<2>(bytes, 38)?);
    let count = usize::from(rays_u) * usize::from(rays_v);
    if count != (DOSE_TILE_EDGE * DOSE_TILE_EDGE) as usize {
        return Err(WorkpieceError::FileCorrupt(format!("dose tile of {rays_u} x {rays_v} cells")));
    }
    let cells = if flags & FLAG_UNIFORM != 0 {
        vec![f32::from_le_bytes(take::<4>(bytes, HEADER_LEN)?); count]
    } else {
        (0..count)
            .map(|i| take::<4>(bytes, HEADER_LEN + 4 * i).map(f32::from_le_bytes))
            .collect::<Result<_, _>>()?
    };
    Ok(DoseRecord {
        id: LayerTileId { layer: LayerKind::Dose, u: i32_at(24)?, v: i32_at(28)? },
        version: u64::from_le_bytes(take::<8>(bytes, 16)?),
        epoch: u32::from_le_bytes(take::<4>(bytes, 8)?),
        pitch_mm: f64_at(40)?,
        origin_mm: (f64_at(48)?, f64_at(56)?),
        cells,
    })
}
