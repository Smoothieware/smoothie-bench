//! Read-side validation of the saved workpiece format (spec 04 section 4.16).
pub(crate) mod layer_payload;

use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::layers::Layers;
use crate::materials::TagTable;
use crate::ops::{EditOp, WorkpieceConfig};
use crate::ray_ops::check_ray;
use crate::resolution::geometry::{cell_counts, cell_of_tile, CellLevels, COARSEST_LEVEL, FINEST_LEVEL};
use crate::resolution::logged_op::LoggedOp;
use crate::tile::{fresh_tile, DenseTile, Tile, TileState};
use crate::types::{tile_edge, Axis, CellId, Interval, TileId};
use bench_types::SimTime;
use serde::{Deserialize, Serialize};

/// File magic.
pub const SBWP_MAGIC: &[u8; 8] = b"SBWPv002";

/// JSON header of a `.sbwp` file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SbwpHeader {
    /// Configuration.
    pub config: WorkpieceConfig,
    /// Stored tiles.
    pub tile_count: u64,
    /// Ops in the op-log section.
    pub op_count: u64,
    /// Tags referenced by interval metadata.
    #[serde(default)]
    pub tags: TagTable,
    /// Whether the optional log stores timestamped entries.
    #[serde(default)]
    pub timestamped_log: bool,
    /// Bytes in the layer section after the tile payloads.
    #[serde(default)]
    pub layer_bytes: u64,
    /// Exact resolution table, including cells without stored material.
    #[serde(default)]
    pub cell_levels: Option<(i8, Vec<(CellId, i8)>)>,
    /// Producer.
    pub producer: String,
}

/// CRC-64/XZ (ECMA-182 polynomial, reflected), the `file_crc64` of `.sbwp`.
#[must_use]
pub fn crc64(bytes: &[u8]) -> u64 {
    const POLY: u64 = 0xC96C_5795_D787_0F42;
    let mut crc = !0u64;
    for &byte in bytes {
        crc ^= u64::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ POLY } else { crc >> 1 };
        }
    }
    !crc
}

/// Validated saved contents, before installation in a live engine.
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
pub(crate) struct ParsedSbwp {
    pub(crate) config: WorkpieceConfig,
    pub(crate) dims: LatticeDims,
    pub(crate) tiles: Vec<Tile>,
    pub(crate) ops: Vec<(EditOp, SimTime)>,
    pub(crate) levels: Option<CellLevels>,
    pub(crate) layers: Option<Layers>,
    pub(crate) tags: TagTable,
}

/// Validates a saved workpiece and returns its lattice dimensions and pitch.
/// # Errors
/// Invalid files return a workpiece format, geometry or memory-limit error.
pub fn inspect_sbwp(bytes: &[u8]) -> Result<LatticeDims, WorkpieceError> {
    Ok(parse_sbwp(bytes)?.dims)
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], WorkpieceError> {
        let end = self.at.saturating_add(n);
        let slice = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| WorkpieceError::FileCorrupt(format!("truncated at {}", self.at)))?;
        self.at = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, WorkpieceError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self) -> Result<u64, WorkpieceError> {
        let s = self.take(8)?;
        let mut b = [0; 8];
        b.copy_from_slice(s);
        Ok(u64::from_le_bytes(b))
    }

    fn i32(&mut self) -> Result<i32, WorkpieceError> {
        self.u32().map(|v| v as i32)
    }
}

fn decode_tile(
    dims: &crate::lattice::LatticeDims,
    id: TileId,
    kind: u8,
    payload: &[u8],
) -> Result<Tile, WorkpieceError> {
    let corrupt = |m: &str| WorkpieceError::FileCorrupt(format!("tile {id}: {m}"));
    match kind {
        0 => Ok(fresh_tile(dims, id, None, 0)),
        1 => {
            let bytes: [u8; 12] = payload.try_into().map_err(|_| corrupt("uniform payload"))?;
            let interval = Interval::from_bytes(&bytes);
            check_ray(&[interval]).map_err(|error| corrupt(&error))?;
            Ok(Tile::uniform(id, Some(interval), 0))
        }
        2 => {
            let edge = usize::from(tile_edge(id.level));
            let mut cursor = Cursor { bytes: payload, at: 0 };
            let live = cursor.u32()? as usize;
            let lens: Vec<u16> = (0..edge * edge)
                .map(|_| cursor.take(2).map(|s| u16::from_le_bytes([s[0], s[1]])))
                .collect::<Result<_, _>>()?;
            let mut dense = DenseTile::filled(edge as u16, &[], &|i| lens[i] != u16::MAX);
            let mut total = 0;
            for (index, &len) in lens.iter().enumerate() {
                if len == u16::MAX {
                    continue;
                }
                let ray: Vec<Interval> = (0..len)
                    .map(|_| cursor.take(12).map(|s| Interval::from_bytes(s.try_into().unwrap_or(&[0; 12]))))
                    .collect::<Result<_, _>>()?;
                check_ray(&ray).map_err(|error| corrupt(&error))?;
                total += ray.len();
                dense.write_ray(index, &ray, usize::MAX)?;
            }
            if total != live || cursor.at != payload.len() {
                return Err(corrupt("live interval count or payload length"));
            }
            dense.compact();
            let mut tile = Tile::uniform(id, None, 0);
            tile.state = TileState::Dense(dense);
            tile.refresh_hull();
            Ok(tile)
        }
        _ => Err(corrupt("unknown tile kind")),
    }
}

pub(crate) fn parse_sbwp(bytes: &[u8]) -> Result<ParsedSbwp, WorkpieceError> {
    if bytes.len() < 28 || &bytes[..8] != SBWP_MAGIC {
        if bytes.starts_with(b"SBWPv") {
            return Err(WorkpieceError::VersionUnsupported(
                String::from_utf8_lossy(&bytes[..bytes.len().min(8)]).into_owned(),
            ));
        }
        return Err(WorkpieceError::FileCorrupt("not a .sbwp file".into()));
    }
    let (body, tail) = bytes.split_at(bytes.len() - 8);
    if crc64(body) != u64::from_le_bytes(tail.try_into().unwrap_or_default()) {
        return Err(WorkpieceError::FileCorrupt("file checksum mismatch".into()));
    }
    let mut cursor = Cursor { bytes: body, at: 8 };
    let json_len = cursor.u32()? as usize;
    let json = cursor.take(json_len)?.to_vec();
    if crc32fast::hash(&json) != cursor.u32()? {
        return Err(WorkpieceError::FileCorrupt("header checksum mismatch".into()));
    }
    let header: SbwpHeader =
        serde_json::from_slice(&json).map_err(|e| WorkpieceError::FileCorrupt(e.to_string()))?;
    // The count is untrusted: an entry takes 31 bytes, so the file bounds it.
    let max_entries = body.len().saturating_sub(cursor.at) / 31;
    if header.tile_count > max_entries as u64 {
        return Err(WorkpieceError::FileCorrupt("tile index count exceeds file length".into()));
    }
    let mut index = Vec::with_capacity(header.tile_count as usize);
    let mut expected_offset = 0u64;
    let mut previous_id = None;
    for _ in 0..header.tile_count {
        let head = cursor.take(2)?.to_vec();
        let axis = Axis::from_wire(head[0]).ok_or_else(|| WorkpieceError::FileCorrupt("axis".into()))?;
        let id = TileId { axis, level: head[1] as i8, u: cursor.i32()?, v: cursor.i32()?, w: cursor.i32()? };
        let kind = cursor.take(1)?[0];
        let (offset, len, crc) = (cursor.u64()?, cursor.u32()?, cursor.u32()?);
        if previous_id.is_some_and(|previous| previous >= id) || offset != expected_offset {
            return Err(WorkpieceError::FileCorrupt("unordered tile index or invalid payload offset".into()));
        }
        previous_id = Some(id);
        expected_offset += u64::from(len);
        index.push((id, kind, len, crc));
    }
    let mut tiles = Vec::with_capacity(index.len());
    let config = header.config;
    let dims = LatticeDims::new(config.bounds_min, config.bounds_max, config.full_pitch_mm)?;
    let mut used_bytes = 0;
    for (id, kind, len, crc) in index {
        if !(FINEST_LEVEL..=COARSEST_LEVEL).contains(&id.level) {
            return Err(WorkpieceError::FileCorrupt(format!("tile {id} has an invalid level")));
        }
        let (u, v) = dims.tile_counts(id.axis, id.level);
        if !(0..u).contains(&id.u) || !(0..v).contains(&id.v) || !(0..dims.layers(id.axis)).contains(&id.w) {
            return Err(WorkpieceError::FileCorrupt(format!("tile {id} is outside the lattice")));
        }
        let payload = cursor.take(len as usize)?;
        if crc32fast::hash(payload) != crc {
            return Err(WorkpieceError::FileCorrupt(format!("tile {id} checksum mismatch")));
        }
        let tile = decode_tile(&dims, id, kind, payload)?;
        used_bytes += tile.byte_size() as u64;
        if used_bytes > config.max_memory_bytes {
            return Err(WorkpieceError::MemoryLimit(used_bytes));
        }
        tiles.push(tile);
    }
    let layer_len = usize::try_from(header.layer_bytes)
        .map_err(|_| WorkpieceError::FileCorrupt("invalid layer section size".into()))?;
    let layers = if layer_len == 0 {
        None
    } else {
        let layer_bytes = cursor.take(layer_len)?;
        Some(layer_payload::decode(layer_bytes, config.max_memory_bytes - used_bytes)?)
    };
    let ops_len = usize::try_from(cursor.u64()?)
        .map_err(|_| WorkpieceError::FileCorrupt("invalid edit log size".into()))?;
    let ops: Vec<(EditOp, SimTime)> = cursor
        .take(ops_len)?
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            if header.timestamped_log {
                serde_json::from_slice::<LoggedOp>(line)
                    .map(|entry| ((*entry.op).clone(), SimTime(entry.sim_time_us)))
            } else {
                serde_json::from_slice::<EditOp>(line).map(|op| (op, SimTime::ZERO))
            }
            .map_err(|error| WorkpieceError::FileCorrupt(error.to_string()))
        })
        .collect::<Result<_, _>>()?;
    if ops.len() as u64 != header.op_count || cursor.at != body.len() {
        return Err(WorkpieceError::FileCorrupt("edit log count or file length mismatch".into()));
    }
    let levels = header
        .cell_levels
        .map(|(default, overrides)| {
            let valid_level = |level| (FINEST_LEVEL..=COARSEST_LEVEL).contains(&level);
            let bounds = cell_counts(&dims);
            if !valid_level(default)
                || overrides.iter().any(|(cell, level)| {
                    !valid_level(*level)
                        || ![cell.x, cell.y, cell.z]
                            .into_iter()
                            .zip(bounds)
                            .all(|(n, bound)| (n as u32) < bound)
                })
                || overrides.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            {
                return Err(WorkpieceError::FileCorrupt("invalid cell level table".into()));
            }
            let levels = CellLevels::from_exceptions(default, overrides);
            if tiles.iter().any(|tile| levels.level(cell_of_tile(&tile.id)) != tile.id.level) {
                return Err(WorkpieceError::FileCorrupt(
                    "tile level differs from the cell level table".into(),
                ));
            }
            Ok(levels)
        })
        .transpose()?;
    Ok(ParsedSbwp { config, dims, tiles, ops, levels, layers, tags: header.tags })
}
