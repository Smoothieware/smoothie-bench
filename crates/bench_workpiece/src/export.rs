//! Export and import (spec 04 4.16, plan 04 WP-30): the lossless `.sbwp` snapshot, binary STL of the closed
//! three-dimensional surface and a 16-bit heightmap PNG. Files are written atomically (temporary file, fsync, rename).
use crate::engine::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::layers::dose::DOSE_TILE_EDGE;
use crate::layers::CellRef;
use crate::ops::InitialShape;
use crate::resolution::geometry::{CellLevels, COARSEST_LEVEL, FINEST_LEVEL};
pub use crate::sbwp::{crc64, SbwpHeader, SBWP_MAGIC};
use crate::sbwp::{layer_payload, parse_sbwp};
use crate::shm::contour::contour_surface;
use crate::shm::surface::{build_heightfield, Heightfield, HeightfieldRegion};
use crate::tile::{Tile, TileState, TileView};
use crate::types::{Axis, TileId};
use std::io::Write;
use std::path::Path;

fn tile_payload(tile: &Tile) -> (u8, Vec<u8>) {
    match &tile.state {
        TileState::Uniform(None) => (0, Vec::new()),
        TileState::Uniform(Some(iv)) => (1, iv.to_bytes().to_vec()),
        TileState::Dense(dense) => {
            let mut out = Vec::new();
            out.extend_from_slice(&dense.live.to_le_bytes());
            for (index, head) in dense.heads.iter().enumerate() {
                let len: u16 = if head.present() { dense.ray(index).len() as u16 } else { u16::MAX };
                out.extend_from_slice(&len.to_le_bytes());
            }
            for index in 0..dense.heads.len() {
                for iv in dense.ray(index) {
                    out.extend_from_slice(&iv.to_bytes());
                }
            }
            (2, out)
        }
    }
}

/// Encodes a workpiece as `.sbwp` bytes (tiles and op log; versions are runtime state and not stored).
#[must_use]
pub fn encode_sbwp(wp: &TriDexelWorkpiece) -> Vec<u8> {
    let log = wp.op_log();
    let retained = wp
        .has_oracle_history
        .then(|| {
            let last = (log.len() as u64).saturating_sub(1);
            let first = if log.truncated_before().is_some() { log.last_reset_at_or_before(last) } else { 0 };
            (first..=last).map(|index| log.get(index)).collect::<Option<Vec<_>>>()
        })
        .flatten()
        .unwrap_or_default();
    // One shared buffer: serializing straight into it avoids an allocation per logged op.
    let mut ops: Vec<u8> = Vec::new();
    for op in &retained {
        let start = ops.len();
        if serde_json::to_writer(&mut ops, op).is_err() {
            ops.truncate(start);
        }
        ops.push(b'\n');
    }
    let layers = layer_payload::encode(wp.layers());
    let header = SbwpHeader {
        config: wp.config().clone(),
        tile_count: wp.tiles().count() as u64,
        op_count: retained.len() as u64,
        tags: wp.tags().clone(),
        timestamped_log: true,
        layer_bytes: layers.len() as u64,
        cell_levels: Some((wp.cell_levels().default_level(), wp.cell_levels().exceptions().collect())),
        producer: format!("smoothie-bench {}", env!("CARGO_PKG_VERSION")),
    };
    let json = serde_json::to_vec(&header).unwrap_or_default();
    let mut out = Vec::new();
    out.extend_from_slice(SBWP_MAGIC);
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&crc32fast::hash(&json).to_le_bytes());
    let payloads: Vec<(TileId, u8, Vec<u8>)> = wp
        .tiles()
        .map(|(id, t)| {
            let (kind, bytes) = tile_payload(t);
            (*id, kind, bytes)
        })
        .collect();
    let mut offset = 0u64;
    for (id, kind, bytes) in &payloads {
        out.push(id.axis.wire());
        out.push(id.level as u8);
        for n in [id.u, id.v, id.w] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.push(*kind);
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&crc32fast::hash(bytes).to_le_bytes());
        offset += bytes.len() as u64;
    }
    for (_, _, bytes) in &payloads {
        out.extend_from_slice(bytes);
    }
    out.extend_from_slice(&layers);
    out.extend_from_slice(&(ops.len() as u64).to_le_bytes());
    out.extend_from_slice(&ops);
    let crc = crc64(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

/// Decodes `.sbwp` bytes into a workpiece of `epoch` (`WP_FILE_CORRUPT`, `WP_VERSION_UNSUPPORTED`).
pub fn decode_sbwp(bytes: &[u8], epoch: u32) -> Result<TriDexelWorkpiece, WorkpieceError> {
    let parsed = parse_sbwp(bytes)?;
    let mut config = parsed.config;
    let initial = std::mem::replace(&mut config.initial, InitialShape::Empty);
    let mut wp = TriDexelWorkpiece::create(config, epoch)?;
    if let Some(layers) = parsed.layers {
        wp.install_layers(layers);
    }
    wp.install_timed(parsed.tiles, parsed.ops, initial);
    if let Some(levels) = parsed.levels {
        wp.install_levels(levels);
    }
    *wp.tags_mut() = parsed.tags;
    Ok(wp)
}

/// Writes `bytes` to `path` atomically.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), WorkpieceError> {
    let directory = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    std::fs::File::open(directory)?.sync_all()?;
    Ok(())
}

/// The heightfield of the whole part at level 0 (coarser cells upsampled).
#[must_use]
pub fn full_heightfield(wp: &TriDexelWorkpiece) -> Heightfield {
    heightfield_at(wp, 0)
}

/// The heightfield of the whole part at `level` (coarser cells upsampled, finer cells reduced).
#[must_use]
pub fn heightfield_at(wp: &TriDexelWorkpiece, level: i8) -> Heightfield {
    let dims = wp.dims();
    let (width, height) = dims.ray_counts(Axis::Z, level);
    let region = HeightfieldRegion {
        a0: 0,
        b0: 0,
        width,
        height,
        level,
        pitch_mm: dims.pitch_at(level),
        origin: dims.origin.to_array(),
    };
    let views: Vec<&dyn TileView> = wp.set_tiles(Axis::Z).into_iter().map(|(_, v)| v).collect();
    build_heightfield(&views, &region, wp.journal().epoch())
}

/// Binary STL of the closed surface of the whole part at full resolution.
pub fn encode_stl(wp: &TriDexelWorkpiece) -> Result<Vec<u8>, WorkpieceError> {
    encode_stl_at_level(wp, 0)
}

/// Binary STL at an explicit resolution. Replays the part if the stored levels do not match.
pub fn encode_stl_at_level(wp: &TriDexelWorkpiece, level: i8) -> Result<Vec<u8>, WorkpieceError> {
    if !(FINEST_LEVEL..=COARSEST_LEVEL).contains(&level) {
        return Err(WorkpieceError::LevelOutOfRange(format!("mesh level {level} out of range")));
    }
    let tiles;
    let views: Vec<&dyn TileView> =
        if wp.cell_levels().is_uniform() && wp.cell_levels().default_level() == level {
            wp.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect()
        } else {
            if !wp.has_oracle_history {
                return Err(WorkpieceError::LogTruncated(
                    "STL export at this level requires edit history".into(),
                ));
            }
            tiles = wp.replay_at(&CellLevels::uniform(level))?;
            tiles.values().map(|tile| tile.as_ref() as &dyn TileView).collect()
        };
    let mesh = contour_surface(&views, wp.dims(), level, wp.journal().epoch());
    let triangles = mesh.indices.len() / 3;
    let mut out = Vec::with_capacity(84 + triangles * 50);
    let mut title = [0u8; 80];
    let text = format!("smoothie-bench workpiece {}", wp.config().id);
    title[..text.len().min(80)].copy_from_slice(&text.as_bytes()[..text.len().min(80)]);
    out.extend_from_slice(&title);
    out.extend_from_slice(&(triangles as u32).to_le_bytes());
    for t in mesh.indices.chunks_exact(3) {
        let point = |i: u32| glam::Vec3::from_array(mesh.positions[i as usize]);
        let [a, b, c] = [point(t[0]), point(t[1]), point(t[2])];
        let normal = (b - a).cross(c - a).normalize_or_zero();
        for c in normal.to_array() {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for &i in t {
            let p = mesh.positions[i as usize];
            for (k, c) in p.iter().enumerate() {
                out.extend_from_slice(&((f64::from(*c) + mesh.origin[k]) as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&[0, 0]);
    }
    Ok(out)
}

/// 16-bit greyscale heightmap PNG of the top surface, `[z_min, z_max] -> [0, 65535]`, empty rays 0.
pub fn encode_heightmap_png(wp: &TriDexelWorkpiece) -> Result<(Vec<u8>, f64, f64), WorkpieceError> {
    let hf = full_heightfield(wp);
    let z_min = wp.dims().origin.z;
    let z_max = z_min + wp.dims().extent.z;
    let mut data = Vec::with_capacity(hf.top.len() * 2);
    // PNG rows run top to bottom: flip Y so the image looks like the part seen from above.
    for j in (0..hf.height).rev() {
        for i in 0..hf.width {
            let top = hf.top[(j * hf.width + i) as usize];
            let value = if top.is_nan() {
                0
            } else {
                (((f64::from(top) - z_min) / (z_max - z_min)).clamp(0.0, 1.0) * 65535.0).round() as u16
            };
            data.extend_from_slice(&value.to_be_bytes());
        }
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, hf.width, hf.height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().map_err(|e| WorkpieceError::Io(e.to_string()))?;
        writer.write_image_data(&data).map_err(|e| WorkpieceError::Io(e.to_string()))?;
    }
    Ok((out, z_min, z_max))
}

/// Indexed PNG of an axis-aligned workpiece slice. Air (index zero) is transparent.
///
/// # Errors
/// The slice cannot be sampled or encoded.
pub fn encode_slice_png(
    wp: &TriDexelWorkpiece,
    axis: Axis,
    position_mm: f64,
    downsample: bool,
    exact: bool,
) -> Result<Vec<u8>, WorkpieceError> {
    let slice = wp.slice(axis, position_mm, downsample, exact)?;
    let palette: Vec<u8> = wp.config().materials.entries.iter().flat_map(|entry| entry.color_srgb).collect();
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, slice.width, slice.height);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(palette);
        encoder.set_trns(vec![0]);
        let mut writer = encoder.write_header().map_err(|e| WorkpieceError::Io(e.to_string()))?;
        writer.write_image_data(&slice.material_ids).map_err(|e| WorkpieceError::Io(e.to_string()))?;
    }
    Ok(out)
}

/// Largest side of an exported dose map; coarser mips are chosen above it.
const DOSE_EXPORT_MAX_SIDE: u32 = 1024;

/// The laser dose layer as an `SBHF` payload (spec 06 section 6.14.7): `top` holds J/mm² over the rectangle of
/// dosed tiles, `2^mip` cells per sample side (the largest dose of the block). A coarser mip than asked is used
/// when the rectangle would exceed 1024 samples a side. An undosed layer gives an empty map.
#[must_use]
pub fn encode_dose_sbhf(wp: &TriDexelWorkpiece, mip: u8) -> Vec<u8> {
    encode_dose_sbhf_mapped(wp, mip, |dose| dose)
}

/// [`encode_dose_sbhf`] with `map` applied to the largest dose of every sample (surface marking views).
#[must_use]
pub fn encode_dose_sbhf_mapped(wp: &TriDexelWorkpiece, mip: u8, map: impl Fn(f32) -> f32) -> Vec<u8> {
    encode_dose_sbhf_region(wp, mip, None, map)
}

/// [`encode_dose_sbhf_mapped`] limited to the cells whose centres lie in `region`
/// (`[x0, y0, x1, y1]`, part frame, mm).
#[must_use]
pub fn encode_dose_sbhf_region(
    wp: &TriDexelWorkpiece,
    mip: u8,
    region: Option<[f64; 4]>,
    map: impl Fn(f32) -> f32,
) -> Vec<u8> {
    let dose = &wp.layers().dose;
    let edge = DOSE_TILE_EDGE;
    let keys: Vec<(u32, u32)> = dose
        .tiles
        .keys()
        .filter_map(|&(u, v)| Some((u32::try_from(u).ok()?, u32::try_from(v).ok()?)))
        .collect();
    let low = |f: fn(&(u32, u32)) -> u32| keys.iter().map(f).min().unwrap_or(0) * edge;
    let high = |f: fn(&(u32, u32)) -> u32| keys.iter().map(f).max().map_or(0, |m| (m + 1) * edge);
    let (mut i0, mut j0) = (low(|k| k.0), low(|k| k.1));
    let (mut i1, mut j1) = (high(|k| k.0), high(|k| k.1));
    if let Some([x0, y0, x1, y1]) = region {
        // First cell with its centre at or past `from`, and first cell past `to`.
        let first = |from: f64, origin: f64| ((from - origin) / dose.pitch_mm - 0.5).ceil().max(0.0) as u32;
        let end =
            |to: f64, origin: f64| (((to - origin) / dose.pitch_mm - 0.5).floor() + 1.0).max(0.0) as u32;
        (i0, j0) = (i0.max(first(x0, dose.origin.x)), j0.max(first(y0, dose.origin.y)));
        (i1, j1) = (i1.min(end(x1, dose.origin.x)).max(i0), j1.min(end(y1, dose.origin.y)).max(j0));
    }
    let (cells_x, cells_y) = (i1 - i0, j1 - j0);
    let mut mip = u32::from(mip.min(16));
    while cells_x.max(cells_y).div_ceil(1 << mip) > DOSE_EXPORT_MAX_SIDE {
        mip += 1;
    }
    let block = 1_u32 << mip;
    let (width, height) = (cells_x.div_ceil(block), cells_y.div_ceil(block));
    let samples = width as usize * height as usize;
    let mut top = vec![0.0_f32; samples];
    for (&(tu, tv), tile) in &dose.tiles {
        let (Ok(u), Ok(v)) = (u32::try_from(tu), u32::try_from(tv)) else { continue };
        for j in 0..edge {
            for i in 0..edge {
                let cell = CellRef { i: u * edge + i, j: v * edge + j };
                if cell.i < i0 || cell.i >= i1 || cell.j < j0 || cell.j >= j1 {
                    continue;
                }
                let at = ((cell.j - j0) / block) as usize * width as usize + ((cell.i - i0) / block) as usize;
                // Read the tile's cell directly: no map lookup per cell.
                top[at] = top[at].max(tile.cells[(j * edge + i) as usize]);
            }
        }
    }
    for value in &mut top {
        *value = map(*value);
    }
    let pitch = dose.pitch_mm * f64::from(block);
    let mut bytes = Heightfield {
        width,
        height,
        level: i8::try_from(mip).unwrap_or(i8::MAX),
        epoch: wp.journal().epoch(),
        version: dose.version,
        pitch_mm: pitch,
        origin_x_mm: dose.origin.x + f64::from(i0) * dose.pitch_mm + 0.5 * pitch,
        origin_y_mm: dose.origin.y + f64::from(j0) * dose.pitch_mm + 0.5 * pitch,
        top,
        bottom: vec![f32::NAN; samples],
        material: vec![0; samples],
        upsampled: false,
    }
    .encode();
    // Spec 06 section 6.14.7: only the `top` layer, flags 0.
    bytes[5] = 0;
    bytes.truncate(64 + 4 * samples);
    bytes
}

/// The strokes of plotter sheet `sheet` as the JSON of spec 06 section 6.14.7 (points are `[x, y, z]` in the
/// part frame, mm; per-point times are not recorded).
#[must_use]
pub fn encode_plotter_json(wp: &TriDexelWorkpiece, sheet: u8) -> Vec<u8> {
    let strokes: Vec<serde_json::Value> = wp.layers().plotter.sheets.get(&sheet).map_or_else(Vec::new, |s| {
        s.all_strokes()
            .map(|stroke| {
                serde_json::json!({
                    "pen_id": stroke.pen.pen_id,
                    "color": stroke.pen.color_srgb,
                    "width_mm": stroke.pen.width_mm,
                    "points": stroke.points,
                })
            })
            .collect()
    });
    serde_json::json!({ "strokes": strokes }).to_string().into_bytes()
}

/// The strokes of plotter sheet `sheet` as an SVG in millimetres, seen from above (+Y up).
#[must_use]
pub fn encode_plotter_svg(wp: &TriDexelWorkpiece, sheet: u8) -> Vec<u8> {
    use std::fmt::Write as _;
    let config = wp.config();
    let (min, max) = (config.bounds_min, config.bounds_max);
    let (width, height) = (max.x - min.x, max.y - min.y);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"0 0 {width} {height}\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n"
    );
    if let Some(sheet) = wp.layers().plotter.sheets.get(&sheet) {
        for stroke in sheet.all_strokes() {
            let [r, g, b] = stroke.pen.color_srgb;
            let mut points = String::new();
            for p in &stroke.points {
                let _ = write!(points, "{:.3},{:.3} ", f64::from(p[0]) - min.x, max.y - f64::from(p[1]));
            }
            let _ = writeln!(
                svg,
                "<polyline stroke=\"#{r:02x}{g:02x}{b:02x}\" stroke-width=\"{}\" points=\"{}\"/>",
                stroke.pen.width_mm,
                points.trim_end()
            );
        }
    }
    svg.push_str("</svg>\n");
    svg.into_bytes()
}
