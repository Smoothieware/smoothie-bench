//! Lightweight schematic thumbnails generated from the same shapes used in every other preview.
use crate::CatalogueEntry;
use bench_config::definition::{Shape, VisualDefinition};
use std::collections::BTreeMap;

const SIZE: usize = 96;

#[derive(Clone, Copy)]
struct Projection {
    center: [f64; 2],
    half_size: [f64; 2],
    ellipse: bool,
    color: [u8; 3],
}

fn project(visual: &VisualDefinition) -> Option<Projection> {
    let [x, y, z] = visual.offset.translation;
    let (half_size, ellipse) = match &visual.shape {
        Shape::Box { size: [width, depth, height] } => {
            ([width * 0.5 + depth * 0.18, height * 0.5 + depth * 0.12], false)
        }
        Shape::Cylinder { radius, height } => ([*radius, height * 0.5 + radius * 0.24], false),
        Shape::Sphere { radius } => ([*radius, *radius], true),
        _ => return None,
    };
    let [red, green, blue, _] = visual.color;
    let color = [red, green, blue].map(|linear| (255.0 * linear.powf(1.0 / 2.2)).round() as u8);
    Some(Projection { center: [x + 0.36 * y, z + 0.24 * y], half_size, ellipse, color })
}

/// Encode a 96 × 96 PNG thumbnail at the component's default dimensions.
/// The result contains no external mesh or font data.
pub fn thumbnail_png(entry: &CatalogueEntry) -> Result<Vec<u8>, String> {
    let mut visuals = entry.evaluate(&BTreeMap::new())?.visuals;
    visuals.sort_by(|left, right| right.offset.translation[1].total_cmp(&left.offset.translation[1]));
    let projections: Vec<_> = visuals.iter().filter_map(project).collect();
    let bounds = |axis| {
        projections.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[min, max], part| {
            let (center, half): (f64, f64) = (part.center[axis], part.half_size[axis]);
            [min.min(center - half), max.max(center + half)]
        })
    };
    let [left, right] = bounds(0);
    let [bottom, top] = bounds(1);
    let scale = (right - left).max(top - bottom) / 80.0;
    if !scale.is_finite() || scale <= 0.0 {
        return Err("catalogue projection has no finite visible bounds".to_owned());
    }
    let mut pixels = vec![0; SIZE * SIZE * 3];
    for (index, pixel) in pixels.chunks_exact_mut(3).enumerate() {
        let x = (index % SIZE) as f64 + 0.5 - SIZE as f64 * 0.5;
        let y = SIZE as f64 * 0.5 - (index / SIZE) as f64 - 0.5;
        let point =
            [x.mul_add(scale, f64::midpoint(left, right)), y.mul_add(scale, f64::midpoint(bottom, top))];
        let mut color = [24, 31, 43];
        for part in &projections {
            let x = ((point[0] - part.center[0]) / part.half_size[0]).abs();
            let y = ((point[1] - part.center[1]) / part.half_size[1]).abs();
            let edge = if part.ellipse { x.hypot(y) } else { x.max(y) };
            if edge <= 1.0 {
                color = if edge > 0.92 { part.color.map(|c| c / 2) } else { part.color };
            }
        }
        pixel.copy_from_slice(&color);
    }
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, SIZE as u32, SIZE as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(&pixels).map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())?;
    Ok(output)
}
