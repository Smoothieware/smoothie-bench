//! Pen plotting (spec 05 5.7, plan 05 PR-14): a pen tool draws strokes on the workpiece's top face, which is
//! the sheet. With a pen servo or solenoid the segment says whether the pen is down; otherwise it is down while
//! its tip is at or below the sheet (within [`CONTACT_TOLERANCE_MM`]), so a Z axis drives it. The speed limits
//! are synthetic development values.
use crate::process::{EditToken, PendingEdit, Process, ProcessOutput, WorkpieceQuery};
use crate::tools::ToolLibrary;
use crate::warnings;
use bench_config::definition::tools::ToolKind;
use bench_config::definition::PlotSheet;
use bench_machine::ToolMotionSegment;
use bench_types::ToolId;
use bench_workpiece::layers::{LayerOp, PenStyle};
use bench_workpiece::ops::{EditOp, EditReport};
use glam::{DVec2, DVec3};
use std::collections::BTreeMap;

/// Height above the sheet at which the pen still draws, mm.
pub const CONTACT_TOLERANCE_MM: f64 = 0.05;
/// Drawing faster than this is taken for a travel move made with the pen down, mm/s.
pub const TRAVEL_SPEED_MM_S: f64 = 100.0;
/// Drawing faster than this tears the sheet, mm/s.
pub const TEAR_SPEED_MM_S: f64 = 200.0;
/// The sheet the workpiece stands for.
const SHEET: u8 = 0;

/// Counters for the UI.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlotStats {
    /// Strokes started.
    pub strokes: u64,
    /// Path drawn, mm.
    pub drawn_mm: f64,
    /// Path travelled with the pen up, mm.
    pub travel_mm: f64,
    /// Inked area (length times line width), mm².
    pub ink_mm2: f64,
}

/// The plotter process.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)] // independent once-only warning latches
pub struct PlotProcess {
    library: ToolLibrary,
    stats: PlotStats,
    /// The pen of the open stroke.
    open: Option<PenStyle>,
    warned_travel: bool,
    warned_tear: bool,
    warned_off: bool,
    /// Inked area per pen id, mm².
    used_mm2: BTreeMap<String, f64>,
    warned_dry: bool,
    sheet: Option<PlotSheet>,
    /// Lowest corner of the workpiece in the sheet's frame (the part frame), mm.
    origin: DVec2,
}

impl PlotProcess {
    /// A process drawing with the pens of `library`.
    #[must_use]
    pub fn new(library: ToolLibrary) -> Self {
        Self {
            library,
            stats: PlotStats::default(),
            open: None,
            warned_travel: false,
            warned_tear: false,
            warned_off: false,
            used_mm2: BTreeMap::new(),
            warned_dry: false,
            sheet: None,
            origin: DVec2::ZERO,
        }
    }

    /// Judges the sheet's edges and paper by `sheet` instead of the workpiece's top face.
    #[must_use]
    pub fn with_sheet(mut self, sheet: Option<PlotSheet>) -> Self {
        self.sheet = sheet;
        self
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> &PlotStats {
        &self.stats
    }

    fn pen(&self, segment: &ToolMotionSegment) -> Option<(PenStyle, String)> {
        let tool = self.library.get(segment.tool.as_ref()?).filter(|t| t.kind == ToolKind::Pen)?;
        let pens = self.library.iter().filter(|t| t.kind == ToolKind::Pen);
        let index = pens.take_while(|t| t.id != tool.id).count();
        let style = PenStyle {
            pen_id: u8::try_from(index).unwrap_or(u8::MAX),
            color_srgb: tool.color_srgb.unwrap_or([0, 0, 0]),
            width_mm: tool.diameter_mm as f32,
        };
        Some((style, tool.id.as_str().to_owned()))
    }

    fn emit(process: usize, segment: &ToolMotionSegment, op: LayerOp, out: &mut ProcessOutput) {
        let token = EditToken {
            process,
            segment_id: segment.id,
            assembly_id: segment.assembly_id.clone(),
            tool: segment.tool.clone(),
            t0: segment.t0,
            t1: segment.t1,
            path_mm: 0.0,
            rpm: 0.0,
            tip_part_mm: None,
        };
        out.edits.push(PendingEdit { token, op: EditOp::LayerOp { layer: op } });
    }

    fn lift(&mut self, process: usize, segment: &ToolMotionSegment, out: &mut ProcessOutput) {
        if self.open.take().is_some() {
            Self::emit(process, segment, LayerOp::PlotEndStroke { sheet: SHEET }, out);
        }
    }

    fn latch(latched: &mut bool, active: bool, code: &'static str, subject: &str, out: &mut ProcessOutput) {
        if active && !*latched {
            let meaning = warnings::lookup(code).map_or("", |c| c.meaning);
            out.warnings.push(warnings::warning(code, subject, meaning.to_owned()));
        }
        *latched = active;
    }
}

impl Process for PlotProcess {
    fn save_state(&self) -> Option<Vec<u8>> {
        let latches = (self.warned_travel, self.warned_tear, self.warned_off, self.warned_dry);
        postcard::to_stdvec(&(&self.stats, &self.open, latches, &self.used_mm2, self.origin)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((stats, open, latches, used_mm2, origin)) = postcard::from_bytes(bytes) else { return false };
        self.stats = stats;
        self.open = open;
        (self.warned_travel, self.warned_tear, self.warned_off, self.warned_dry) = latches;
        self.used_mm2 = used_mm2;
        self.origin = origin;
        true
    }

    fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        self.used_mm2
            .iter()
            .map(|(pen, used)| bench_types::consumable::ConsumableView {
                id: pen.clone(),
                kind: "pen".to_owned(),
                used: *used,
                limit: self.library.get(&ToolId::new(pen.as_str())).and_then(|t| t.ink_capacity_mm2),
                unit: "mm2".to_owned(),
            })
            .collect()
    }

    fn set_part_origin(&mut self, origin: DVec3) {
        self.origin = origin.truncate();
    }

    fn name(&self) -> &'static str {
        "plot"
    }

    fn on_segment(
        &mut self,
        process: usize,
        segment: &ToolMotionSegment,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let Some((style, tool)) = self.pen(segment) else {
            self.lift(process, segment, out);
            return;
        };
        let (from, to) = (segment.from.translation, segment.to.translation);
        let length = from.distance(to);
        let seconds = segment.t1.0.saturating_sub(segment.t0.0) as f64 * 1e-6;
        let bounds = workpiece.bounds();
        let sheet_z = bounds.map_or(0.0, |(_, max)| max.z);
        let down = |p: DVec3| segment.pen_down.unwrap_or(p.z <= sheet_z + CONTACT_TOLERANCE_MM);
        if !down(to) {
            self.stats.travel_mm += length;
            self.lift(process, segment, out);
            return;
        }
        let edges = self.sheet.map_or_else(
            || bounds.map(|(min, max)| (min.truncate(), max.truncate())),
            |sheet| {
                let min = DVec2::from_array(sheet.origin_mm) - self.origin;
                Some((min, min + DVec2::from_array(sheet.size_mm)))
            },
        );
        let inside = |p: DVec3| {
            edges.is_some_and(|(min, max)| p.truncate().cmpge(min).all() && p.truncate().cmple(max).all())
        };
        let off = !inside(to) || (down(from) && !inside(from));
        Self::latch(&mut self.warned_off, off, warnings::PLOT_OFF_SHEET, &tool, out);
        // A plunge only marks where it lands.
        let drawing = down(from);
        let speed = if drawing && seconds > 0.0 { length / seconds } else { 0.0 };
        Self::latch(
            &mut self.warned_travel,
            speed > TRAVEL_SPEED_MM_S,
            warnings::PLOT_PEN_DOWN_RAPID,
            &tool,
            out,
        );
        let tear = self.sheet.and_then(|sheet| sheet.max_feed_mm_s).unwrap_or(TEAR_SPEED_MM_S);
        Self::latch(&mut self.warned_tear, speed > tear, warnings::PLOT_PAPER_TEAR, &tool, out);
        if off {
            self.lift(process, segment, out);
            return;
        }
        let capacity =
            segment.tool.as_ref().and_then(|id| self.library.get(id)).and_then(|t| t.ink_capacity_mm2);
        let dry =
            capacity.is_some_and(|capacity| self.used_mm2.get(&tool).is_some_and(|used| *used >= capacity));
        Self::latch(&mut self.warned_dry, dry, warnings::PLOT_PEN_DRY, &tool, out);
        if dry {
            self.lift(process, segment, out);
            return;
        }
        let point = |p: DVec3| [p.x as f32, p.y as f32, sheet_z as f32];
        let mut points = Vec::with_capacity(2);
        if self.open != Some(style) {
            self.stats.strokes += 1;
            if drawing {
                points.push(point(from));
            }
            self.open = Some(style);
            points.push(point(to));
        } else if length > 0.0 {
            points.push(point(to));
        }
        if drawing {
            self.stats.drawn_mm += length;
            let inked = length * f64::from(style.width_mm);
            self.stats.ink_mm2 += inked;
            *self.used_mm2.entry(tool.clone()).or_default() += inked;
        }
        if !points.is_empty() {
            let op = LayerOp::PlotAppend { sheet: SHEET, pen: style, points, pen_down: true };
            Self::emit(process, segment, op, out);
        }
    }

    fn on_edit_report(
        &mut self,
        _token: &EditToken,
        _report: &EditReport,
        _workpiece: &dyn WorkpieceQuery,
        _out: &mut ProcessOutput,
    ) {
    }

    fn on_reset(&mut self) {
        self.stats = PlotStats::default();
        self.open = None;
        self.warned_travel = false;
        self.warned_tear = false;
        self.warned_off = false;
        self.used_mm2.clear();
        self.warned_dry = false;
    }

    fn stats_json(&self) -> serde_json::Value {
        serde_json::json!({
            "strokes": self.stats.strokes,
            "drawn_mm": self.stats.drawn_mm,
            "travel_mm": self.stats.travel_mm,
            "ink_mm2": self.stats.ink_mm2,
        })
    }
}
