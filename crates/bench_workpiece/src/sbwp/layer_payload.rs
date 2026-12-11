//! Snapshot payload for dose tiles and plotter strokes. Runtime versions are assigned on load.
use super::Cursor;
use crate::error::WorkpieceError;
use crate::layers::dose::{DoseTile, DOSE_TILE_EDGE, MIN_LAYER_PITCH_MM};
use crate::layers::plotter::{PenStyle, Sheet, Stroke};
use crate::layers::Layers;
use glam::DVec2;

const DOSE_CELLS: usize = (DOSE_TILE_EDGE * DOSE_TILE_EDGE) as usize;

fn corrupt(reason: &str) -> WorkpieceError {
    WorkpieceError::FileCorrupt(format!("layers: {reason}"))
}

#[cfg(feature = "engine")]
pub(crate) fn encode(layers: &Layers) -> Vec<u8> {
    let mut out = Vec::new();
    let dose = &layers.dose;
    for value in [dose.origin.x, dose.origin.y, dose.pitch_mm] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    for count in [dose.size.0, dose.size.1, dose.tiles.len() as u32] {
        out.extend_from_slice(&count.to_le_bytes());
    }
    for (&(u, v), tile) in &dose.tiles {
        out.extend_from_slice(&u.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
        let mut cells = tile.cells.iter().copied().peekable();
        while let Some(dose) = cells.next() {
            out.extend_from_slice(&dose.to_le_bytes());
            if dose == 0.0 {
                let mut run = 1;
                while cells.next_if_eq(&0.0).is_some() {
                    run += 1;
                }
                write_varint(&mut out, run);
            }
        }
    }

    out.extend_from_slice(&(layers.plotter.max_points_per_sheet as u64).to_le_bytes());
    out.extend_from_slice(&(layers.plotter.sheets.len() as u32).to_le_bytes());
    for (&id, sheet) in &layers.plotter.sheets {
        out.extend([id, u8::from(sheet.open.is_some())]);
        out.extend_from_slice(&sheet.dropped_points.to_le_bytes());
        write_varint(&mut out, sheet.all_strokes().count() as u32);
        for stroke in sheet.all_strokes() {
            let pen = stroke.pen;
            out.push(pen.pen_id);
            out.extend(pen.color_srgb);
            out.extend_from_slice(&pen.width_mm.to_le_bytes());
            write_varint(&mut out, stroke.points.len() as u32);
            let mut previous = [0; 3];
            for point in &stroke.points {
                for (value, previous) in point.iter().zip(&mut previous) {
                    let bits = value.to_bits();
                    write_varint(&mut out, bits ^ *previous);
                    *previous = bits;
                }
            }
        }
    }
    out
}

pub(super) fn decode(bytes: &[u8], memory_limit: u64) -> Result<Layers, WorkpieceError> {
    let mut cursor = Cursor { bytes, at: 0 };
    let mut layers = Layers::default();
    let dose = &mut layers.dose;
    dose.origin = DVec2::new(f64::from_bits(cursor.u64()?), f64::from_bits(cursor.u64()?));
    dose.pitch_mm = f64::from_bits(cursor.u64()?);
    dose.size = (cursor.u32()?, cursor.u32()?);
    let tile_count = cursor.u32()?;
    if !dose.origin.is_finite()
        || !dose.pitch_mm.is_finite()
        || (dose.pitch_mm < MIN_LAYER_PITCH_MM && (tile_count > 0 || dose.size != (0, 0)))
    {
        return Err(corrupt("invalid dose geometry"));
    }
    let mut used = u64::from(tile_count) * (DOSE_CELLS as u64) * 4;
    if used > memory_limit {
        return Err(WorkpieceError::MemoryLimit(used));
    }
    for _ in 0..tile_count {
        let u = cursor.i32()?;
        let v = cursor.i32()?;
        if (u as u32) >= dose.size.0.div_ceil(DOSE_TILE_EDGE)
            || (v as u32) >= dose.size.1.div_ceil(DOSE_TILE_EDGE)
        {
            return Err(corrupt("dose tile outside its lattice"));
        }
        let mut cells = Vec::with_capacity(DOSE_CELLS);
        while cells.len() < DOSE_CELLS {
            let value = f32::from_bits(cursor.u32()?);
            if value == 0.0 {
                let run = read_varint(&mut cursor)? as usize;
                if run == 0 || run > DOSE_CELLS - cells.len() {
                    return Err(corrupt("invalid zero run"));
                }
                cells.resize(cells.len() + run, 0.0);
            } else {
                if !value.is_finite() || value < 0.0 {
                    return Err(corrupt("invalid dose value"));
                }
                cells.push(value);
            }
        }
        if dose.tiles.insert((u, v), DoseTile { cells: cells.into_boxed_slice(), version: 0 }).is_some() {
            return Err(corrupt("duplicate dose tile"));
        }
    }
    let plotter = &mut layers.plotter;
    plotter.max_points_per_sheet =
        usize::try_from(cursor.u64()?).map_err(|_| corrupt("invalid point limit"))?;
    let count = cursor.u32()?;
    if count > 256 {
        return Err(corrupt("too many plotter sheets"));
    }
    for _ in 0..count {
        let fields = cursor.take(2)?;
        let id = fields[0];
        let open = match fields[1] {
            0 => false,
            1 => true,
            _ => return Err(corrupt("invalid open stroke flag")),
        };
        let mut sheet = Sheet { dropped_points: cursor.u64()?, ..Sheet::default() };
        let count = read_varint(&mut cursor)?;
        if open && count == 0 {
            return Err(corrupt("missing open stroke"));
        }
        for index in 0..count {
            let fields = cursor.take(4)?;
            let pen = PenStyle {
                pen_id: fields[0],
                color_srgb: [fields[1], fields[2], fields[3]],
                width_mm: f32::from_bits(cursor.u32()?),
            };
            if !pen.width_mm.is_finite() || pen.width_mm <= 0.0 {
                return Err(corrupt("invalid pen width"));
            }
            let length = read_varint(&mut cursor)? as usize;
            used += (length as u64) * 12 + std::mem::size_of::<Stroke>() as u64;
            sheet.points = sheet.points.saturating_add(length);
            if used > memory_limit || sheet.points > plotter.max_points_per_sheet {
                return Err(WorkpieceError::MemoryLimit(used));
            }
            if length > cursor.bytes.len().saturating_sub(cursor.at) / 3 {
                return Err(corrupt("plotter points exceed payload"));
            }
            let mut points = Vec::with_capacity(length);
            let mut previous = [0; 3];
            for _ in 0..length {
                for coordinate in &mut previous {
                    *coordinate ^= read_varint(&mut cursor)?;
                }
                let point = previous.map(f32::from_bits);
                if point.iter().any(|coordinate| !coordinate.is_finite()) {
                    return Err(corrupt("non-finite plotter point"));
                }
                points.push(point);
            }
            let stroke = Stroke { pen, points };
            if open && index == count - 1 {
                sheet.open = Some(stroke);
            } else {
                sheet.strokes.push(stroke);
            }
        }
        if plotter.sheets.insert(id, sheet).is_some() {
            return Err(corrupt("duplicate plotter sheet"));
        }
    }
    if cursor.at != bytes.len() {
        return Err(corrupt("unexpected payload bytes"));
    }
    Ok(layers)
}

#[cfg(feature = "engine")]
fn write_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 128 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn read_varint(cursor: &mut Cursor<'_>) -> Result<u32, WorkpieceError> {
    let mut value = 0;
    for offset in [0, 7, 14, 21, 28] {
        let byte = cursor.take(1)?[0];
        if offset == 28 && byte >= 16 {
            return Err(corrupt("varint exceeds 32 bits"));
        }
        value |= u32::from(byte & 0x7f) << offset;
        if byte < 128 {
            return Ok(value);
        }
    }
    Err(corrupt("unterminated varint"))
}
