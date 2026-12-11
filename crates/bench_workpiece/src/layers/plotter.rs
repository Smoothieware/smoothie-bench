//! Plotter layer (spec 04 4.14.2): polylines per sheet, each with its pen. Points are simplified when appended
//! (Douglas-Peucker over the appended run together with the stroke's last kept point, tolerance
//! [`STROKE_TOLERANCE_MM`]), so every kept polyline is within the tolerance of the points given, and a sheet
//! keeps at most `max_points_per_sheet` points (later points are dropped and counted).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Simplification tolerance, mm.
pub const STROKE_TOLERANCE_MM: f32 = 0.01;
/// Default point limit per sheet.
pub const DEFAULT_MAX_POINTS_PER_SHEET: usize = 20_000_000;

/// Look of a pen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PenStyle {
    /// Pen id.
    pub pen_id: u8,
    /// Colour.
    pub color_srgb: [u8; 3],
    /// Line width, mm.
    pub width_mm: f32,
}

/// One polyline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Pen.
    pub pen: PenStyle,
    /// Points, part frame, mm.
    pub points: Vec<[f32; 3]>,
}

/// The strokes of one sheet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    /// Finished strokes, in drawing order.
    pub strokes: Vec<Stroke>,
    /// The stroke being drawn.
    pub open: Option<Stroke>,
    /// Points kept on the sheet.
    pub points: usize,
    /// Points refused by the limit.
    pub dropped_points: u64,
}

impl Sheet {
    /// Finished and open strokes, in drawing order.
    pub fn all_strokes(&self) -> impl Iterator<Item = &Stroke> {
        self.strokes.iter().chain(self.open.iter())
    }
}

/// The plotter layer.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotterLayer {
    /// Sheets by id.
    pub sheets: BTreeMap<u8, Sheet>,
    /// Point limit per sheet.
    pub max_points_per_sheet: usize,
    /// Incremented by every change.
    pub version: u64,
}

impl Default for PlotterLayer {
    fn default() -> Self {
        Self { sheets: BTreeMap::new(), max_points_per_sheet: DEFAULT_MAX_POINTS_PER_SHEET, version: 0 }
    }
}

fn distance_to_segment(point: [f32; 3], start: [f32; 3], end: [f32; 3]) -> f32 {
    let ab = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let ap = [point[0] - start[0], point[1] - start[1], point[2] - start[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let frac = if len2 > 0.0 {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let off = [ap[0] - ab[0] * frac, ap[1] - ab[1] * frac, ap[2] - ab[2] * frac];
    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt()
}

/// Douglas-Peucker: the indices of `points` to keep (first and last always), iterative.
#[must_use]
pub fn simplify(points: &[[f32; 3]], tolerance: f32) -> Vec<usize> {
    if points.len() <= 2 {
        return (0..points.len()).collect();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((first, last)) = stack.pop() {
        let mut worst = (0.0_f32, 0);
        for i in first + 1..last {
            let d = distance_to_segment(points[i], points[first], points[last]);
            if d > worst.0 {
                worst = (d, i);
            }
        }
        if worst.0 > tolerance {
            keep[worst.1] = true;
            stack.push((first, worst.1));
            stack.push((worst.1, last));
        }
    }
    keep.iter().enumerate().filter_map(|(i, k)| k.then_some(i)).collect()
}

impl PlotterLayer {
    /// Appends `points` drawn with `pen` on `sheet` (`pen_down`), or ends the open stroke (`!pen_down`).
    pub fn append(&mut self, sheet: u8, pen: PenStyle, points: &[[f32; 3]], pen_down: bool) {
        self.version += 1;
        let limit = self.max_points_per_sheet;
        let s = self.sheets.entry(sheet).or_default();
        if !pen_down {
            Self::end(s);
            return;
        }
        if s.open.as_ref().is_some_and(|o| o.pen != pen) {
            Self::end(s);
        }
        let open = s.open.get_or_insert_with(|| Stroke { pen, points: Vec::new() });
        let mut run: Vec<[f32; 3]> = open.points.last().copied().into_iter().collect();
        let had_anchor = !run.is_empty();
        run.extend_from_slice(points);
        let kept = simplify(&run, STROKE_TOLERANCE_MM);
        for index in kept.into_iter().skip(usize::from(had_anchor)) {
            if s.points >= limit {
                s.dropped_points += 1;
                continue;
            }
            open.points.push(run[index]);
            s.points += 1;
        }
    }

    fn end(sheet: &mut Sheet) {
        if let Some(stroke) = sheet.open.take() {
            if !stroke.points.is_empty() {
                sheet.strokes.push(stroke);
            }
        }
    }

    /// Ends the open stroke of `sheet`.
    pub fn end_stroke(&mut self, sheet: u8) {
        self.version += 1;
        if let Some(s) = self.sheets.get_mut(&sheet) {
            Self::end(s);
        }
    }

    /// Removes every stroke of `sheet`.
    pub fn clear(&mut self, sheet: u8) {
        self.version += 1;
        self.sheets.remove(&sheet);
    }

    /// The strokes of `sheet` as an SVG document (XY, mm; Y flipped so the drawing reads as seen from above).
    /// Deterministic: fixed number formatting and drawing order.
    #[must_use]
    pub fn to_svg(&self, sheet: u8) -> String {
        let strokes: Vec<&Stroke> =
            self.sheets.get(&sheet).map(|s| s.all_strokes().collect()).unwrap_or_default();
        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for p in strokes.iter().flat_map(|s| s.points.iter()) {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        if lo[0] > hi[0] {
            (lo, hi) = ([0.0; 2], [0.0; 2]);
        }
        let (width, height) = ((hi[0] - lo[0]).max(0.001), (hi[1] - lo[1]).max(0.001));
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.3}mm\" height=\"{height:.3}mm\" viewBox=\"{:.3} {:.3} {width:.3} {height:.3}\">\n",
            lo[0], -hi[1]
        );
        for stroke in strokes {
            let [red, green, blue] = stroke.pen.color_srgb;
            let _ = write!(
                out,
                "<polyline fill=\"none\" stroke=\"#{red:02x}{green:02x}{blue:02x}\" stroke-width=\"{:.3}\" stroke-linecap=\"round\" points=\"",
                stroke.pen.width_mm
            );
            for (index, p) in stroke.points.iter().enumerate() {
                let sep = if index == 0 { "" } else { " " };
                let _ = write!(out, "{sep}{:.3},{:.3}", p[0], -p[1]);
            }
            out.push_str("\"/>\n");
        }
        out.push_str("</svg>\n");
        out
    }
}
