//! Metric camera fixtures store lossless f32 depth as little-endian RGBA bytes.
use bench_render::encode::Images;
use png::{BitDepth, ColorType};
use serde_json::{json, Value};
use std::io::Cursor;

pub const PASSES: [&str; 3] = ["color", "depth", "segmentation"];
const CHANNEL_LIMIT: u8 = 3;
const COLOR_WITHIN: f64 = 0.995;
const COLOR_MEAN: f64 = 0.5;
const RELATIVE_DEPTH: f32 = 0.0005;
const ABSOLUTE_DEPTH_MM: f32 = 0.01;
const LABEL_FRACTION: f64 = 0.001;

pub fn metrics() -> Value {
    json!({
        "color_max_channel_difference": CHANNEL_LIMIT, "color_min_fraction_within": COLOR_WITHIN,
        "color_max_mean_absolute_difference": COLOR_MEAN, "depth_relative": RELATIVE_DEPTH,
        "depth_absolute_mm": ABSOLUTE_DEPTH_MM, "segmentation_max_difference_fraction": LABEL_FRACTION,
        "depth_encoding": "little-endian IEEE-754 float32 in RGBA channels, millimetres"
    })
}

pub fn encode(images: &Images) -> Result<[Vec<u8>; 3], String> {
    let depth = images.depth_mm.iter().flat_map(|depth| depth.to_le_bytes()).collect::<Vec<_>>();
    Ok([
        images.encode("render.png", 90, [0.0, 1000.0])?,
        png_rgba(images.size, &depth)?,
        images.encode("segmentation.png", 90, [0.0, 1000.0])?,
    ])
}

pub fn png_rgba(size: [u32; 2], pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size[0], size[1]);
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(pixels).map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn decode(bytes: &[u8], size: [u32; 2], format: ColorType) -> Result<Vec<u8>, String> {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().map_err(|error| error.to_string())?;
    let info = reader.info();
    if [info.width, info.height] != size || info.color_type != format || info.bit_depth != BitDepth::Eight {
        return Err(format!("expected {size:?} 8-bit {format:?} golden attachment"));
    }
    let mut pixels = vec![0; reader.output_buffer_size()];
    let read = reader.next_frame(&mut pixels).map_err(|error| error.to_string())?;
    pixels.truncate(read.buffer_size());
    Ok(pixels)
}

fn decode_depth(bytes: &[u8], size: [u32; 2]) -> Result<Vec<f32>, String> {
    Ok(decode(bytes, size, ColorType::Rgba)?
        .chunks_exact(4)
        .map(|p| f32::from_le_bytes([p[0], p[1], p[2], p[3]]))
        .collect())
}

fn decode_ids(bytes: &[u8], size: [u32; 2]) -> Result<Vec<u32>, String> {
    Ok(decode(bytes, size, ColorType::Rgb)?
        .chunks_exact(3)
        .map(|p| u32::from_le_bytes([p[2], p[1], p[0], 0]))
        .collect())
}

pub struct Comparison {
    pub passed: bool,
    pub summary: Value,
    pub diff: Option<Vec<u8>>,
}

pub fn compare(actual: &Images, golden: [&[u8]; 3]) -> Result<Comparison, String> {
    let color = decode(golden[0], actual.size, ColorType::Rgba)?;
    let depth = decode_depth(golden[1], actual.size)?;
    let labels = decode_ids(golden[2], actual.size)?;
    let [width, height] = actual.size.map(|side| side as usize);
    let mut diff = vec![0u8; width * height * 4];
    let mut first = None;
    let mut color_eligible = 0usize;
    let mut color_bad = 0usize;
    let mut color_total = 0u64;
    let mut depth_bad = 0usize;
    let mut label_bad = 0usize;
    let mut label_interior_bad = 0usize;
    for (index, ((rgba, output), diff_pixel)) in
        color.chunks_exact(4).zip(actual.color.chunks_exact(4)).zip(diff.chunks_exact_mut(4)).enumerate()
    {
        let x = index % width;
        let y = index / width;
        let neighbors = [
            x.checked_sub(1).map(|_| index - 1),
            (x + 1 < width).then_some(index + 1),
            y.checked_sub(1).map(|_| index - width),
            (y + 1 < height).then_some(index + width),
        ];
        let depth_here = depth[index];
        let depth_edge =
            neighbors.into_iter().flatten().any(|neighbor| depth_edge_at(depth_here, depth[neighbor]));
        let label_here = labels[index];
        let label_boundary = neighbors.into_iter().flatten().any(|neighbor| label_here != labels[neighbor]);
        let deltas = [0, 1, 2, 3].map(|channel| rgba[channel].abs_diff(output[channel]));
        let delta = deltas.into_iter().max().unwrap_or_default();
        let color_differs = !depth_edge && delta > CHANNEL_LIMIT;
        color_eligible += usize::from(!depth_edge);
        color_bad += usize::from(color_differs);
        color_total += deltas.into_iter().map(u64::from).sum::<u64>();
        let observed = actual.depth_mm[index];
        let depth_differs = if depth_here.is_finite() && observed.is_finite() {
            (depth_here - observed).abs() > (depth_here.abs() * RELATIVE_DEPTH).max(ABSOLUTE_DEPTH_MM)
        } else {
            depth_here != f32::INFINITY || observed != f32::INFINITY
        };
        depth_bad += usize::from(depth_differs);
        let label_differs = label_here != actual.labels[index];
        label_bad += usize::from(label_differs);
        label_interior_bad += usize::from(label_differs && !label_boundary);
        if color_differs || depth_differs || label_differs || delta > 0 {
            if first.is_none() {
                first = Some([x, y]);
            }
            diff_pixel.copy_from_slice(&[255, 0, 0, 255]);
        } else {
            diff_pixel.copy_from_slice(&[output[0] / 3, output[1] / 3, output[2] / 3, 255]);
        }
    }
    let pixel_count = width * height;
    let within = 1.0 - color_bad as f64 / color_eligible.max(1) as f64;
    let mean = color_total as f64 / (4 * pixel_count) as f64;
    let label_fraction = label_bad as f64 / pixel_count as f64;
    let passed = within >= COLOR_WITHIN
        && mean <= COLOR_MEAN
        && depth_bad == 0
        && label_interior_bad == 0
        && label_fraction <= LABEL_FRACTION;
    let summary = json!({
        "first_differing_pixel": first, "color_fraction_within": within, "color_mean_absolute_difference": mean,
        "depth_failing_pixels": depth_bad, "segmentation_differences": label_bad,
        "segmentation_interior_differences": label_interior_bad, "segmentation_difference_fraction": label_fraction,
    });
    Ok(Comparison { passed, summary, diff: (!passed).then(|| png_rgba(actual.size, &diff)).transpose()? })
}

fn depth_edge_at(a: f32, b: f32) -> bool {
    if a.is_finite() && b.is_finite() {
        (a - b).abs() > 0.5f32.max(0.005 * a.min(b).abs())
    } else {
        a.is_finite() != b.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_config::definition::ColorSpace;

    #[test]
    fn camera_golden_accepts_quantization_and_rejects_metric_and_label_errors() {
        let mut images = Images {
            size: [64, 64],
            color: vec![30; 64 * 64 * 4],
            color_space: ColorSpace::Srgb,
            depth_mm: vec![300.0; 64 * 64],
            labels: vec![1; 64 * 64],
            normals: vec![],
        };
        images.depth_mm[9] = f32::INFINITY;
        images.labels[9] = 0;
        let baseline = encode(&images).unwrap();
        let baseline = baseline.each_ref().map(Vec::as_slice);
        images.color[0] += 3;
        images.depth_mm[0] += 0.1;
        assert!(compare(&images, baseline).unwrap().passed);
        images.depth_mm[9] = 300.0;
        assert!(!compare(&images, baseline).unwrap().passed);
        images.depth_mm[9] = f32::INFINITY;
        images.labels[0] = 2;
        let result = compare(&images, baseline).unwrap();
        assert!(!result.passed && result.diff.is_some());
    }
}
