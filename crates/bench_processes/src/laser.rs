//! Laser burning (spec 05 5.6, plan 05 PR-13): each segment with the beam firing deposits its energy into the
//! workpiece's dose layer and removes material where the accumulated dose passes the material's cut threshold.
//!
//! The beam is vertical in the part frame. A material's response is the one written in its library entry,
//! else a built-in synthetic value by category; neither is a measurement of any real laser or stock.
use crate::process::{EditToken, PendingEdit, Process, ProcessOutput, WorkpieceQuery};
use crate::warnings;
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_workpiece::layers::{CellRef, DoseLayer, Falloff, LayerOp};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{EditOp, EditReport};
use bench_workpiece::types::MaterialId;
pub use bench_workpiece::LaserResponse;
use glam::DVec2;
use std::collections::BTreeSet;

/// Most beam positions simulated in one segment.
const MAX_STEPS: u32 = 20_000;
/// Beam quality factor of the defocus model.
const M_SQUARED: f64 = 1.5;
/// Below this speed a firing beam counts as stationary, mm/s.
const STATIONARY_MM_S: f64 = 1.0;

/// The laser head.
#[derive(Debug, Clone, PartialEq)]
pub struct LaserParams {
    /// Peripheral id, the subject of warnings.
    pub peripheral_id: String,
    /// Power at full duty, W.
    pub max_power_w: f64,
    /// Spot diameter at focus, mm.
    pub spot_diameter_mm: f64,
    /// Wavelength, nm.
    pub wavelength_nm: f64,
    /// Distance from the tool tip down to the focus, mm; `None` treats every surface as in focus.
    pub focus_distance_mm: Option<f64>,
}

/// Counters for the UI.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LaserStats {
    /// Energy sent onto the workpiece, J.
    pub energy_j: f64,
    /// Material removed, mm³.
    pub removed_mm3: f64,
    /// Time the beam fired over material, s.
    pub firing_s: f64,
}

/// The laser process of one head.
#[derive(Debug)]
pub struct LaserProcess {
    params: LaserParams,
    materials: MaterialTable,
    stats: LaserStats,
    stationary_s: f64,
    warned_no_material: bool,
    warned_stationary: bool,
    warned_rapid: bool,
}

impl LaserProcess {
    /// A process for `params`.
    #[must_use]
    pub fn new(params: LaserParams, materials: MaterialTable) -> Self {
        Self {
            params,
            materials,
            stats: LaserStats::default(),
            stationary_s: 0.0,
            warned_no_material: false,
            warned_stationary: false,
            warned_rapid: false,
        }
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> &LaserStats {
        &self.stats
    }

    /// Beam radius (1/e²) at `defocus_mm` from the focus, mm.
    fn radius_at(&self, defocus_mm: f64) -> f64 {
        let waist = (self.params.spot_diameter_mm / 2.0).max(1e-3);
        let rayleigh = std::f64::consts::PI * waist * waist / (M_SQUARED * self.params.wavelength_nm * 1e-6);
        waist * (1.0 + (defocus_mm / rayleigh).powi(2)).sqrt()
    }

    fn warn(&self, code: &'static str, message: String, out: &mut ProcessOutput) {
        out.warnings.push(warnings::warning(code, &self.params.peripheral_id, message));
    }
}

impl Process for LaserProcess {
    fn save_state(&self) -> Option<Vec<u8>> {
        let latches = (self.warned_no_material, self.warned_stationary, self.warned_rapid);
        postcard::to_stdvec(&(&self.stats, self.stationary_s, latches)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((stats, stationary_s, latches)) = postcard::from_bytes(bytes) else { return false };
        self.stats = stats;
        self.stationary_s = stationary_s;
        (self.warned_no_material, self.warned_stationary, self.warned_rapid) = latches;
        true
    }

    fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        if self.stats.firing_s <= 0.0 {
            return Vec::new();
        }
        vec![bench_types::consumable::ConsumableView {
            id: self.params.peripheral_id.clone(),
            kind: "laser_tube".to_owned(),
            used: self.stats.firing_s / 3600.0,
            limit: None,
            unit: "h".to_owned(),
        }]
    }

    fn name(&self) -> &'static str {
        "laser"
    }

    fn on_segment(
        &mut self,
        process: usize,
        segment: &ToolMotionSegment,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let power = f64::from(segment.laser_power).min(self.params.max_power_w);
        let seconds = segment.t1.0.saturating_sub(segment.t0.0) as f64 * 1e-6;
        if power.is_nan() || power <= 0.0 || seconds <= 0.0 {
            self.stationary_s = 0.0;
            self.warned_rapid = false;
            return;
        }
        if segment.kind != SegmentKind::Rapid {
            self.warned_rapid = false;
        } else if !self.warned_rapid {
            self.warned_rapid = true;
            self.warn(warnings::LASER_ON_DURING_RAPID, "beam on during a rapid move".to_owned(), out);
        }
        let (from, to) = (segment.from.translation, segment.to.translation);
        let length = (to - from).length();
        if length / seconds < STATIONARY_MM_S && power > self.params.max_power_w / 2.0 {
            self.stationary_s += seconds;
            if self.stationary_s > 1.0 && !self.warned_stationary {
                self.warned_stationary = true;
                self.warn(
                    warnings::LASER_OVERPOWER_STATIONARY,
                    format!("{power:.1} W held on one spot for more than 1 s"),
                    out,
                );
            }
        } else {
            self.stationary_s = 0.0;
            self.warned_stationary = false;
        }
        let Some(existing) = workpiece.dose_layer().filter(|layer| layer.pitch_mm > 0.0) else {
            if !self.warned_no_material {
                self.warned_no_material = true;
                self.warn(warnings::LASER_NO_MATERIAL, "beam on with no workpiece".to_owned(), out);
            }
            return;
        };
        let top = workpiece.bounds().map_or(0.0, |(_, max)| max.z) + 1.0;
        let spacing = existing.pitch_mm / 2.0;
        let steps = (length / spacing).ceil().clamp(1.0, f64::from(MAX_STEPS)) as u32;
        let joules = power * seconds / f64::from(steps);
        // This segment's own deposits, on an empty copy of the lattice.
        // Built field by field: `..existing.clone()` would deep-copy every tile just to drop them.
        let mut added = DoseLayer {
            pitch_mm: existing.pitch_mm,
            origin: existing.origin,
            size: existing.size,
            tiles: std::collections::BTreeMap::default(),
            version: 0,
        };
        let mut touched: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut deposits = Vec::new();
        let mut worst_spot: f64 = 0.0;
        for step in 0..steps {
            let at = from.lerp(to, (f64::from(step) + 0.5) / f64::from(steps));
            let Some(surface) = workpiece.surface_below(at.x, at.y, top).filter(|z| *z <= at.z + 1e-6) else {
                continue;
            };
            let defocus = self.params.focus_distance_mm.map_or(0.0, |focus| (at.z - surface) - focus);
            let radius = self.radius_at(defocus);
            worst_spot = worst_spot.max(radius / self.radius_at(0.0));
            let center = DVec2::new(at.x, at.y);
            let deposit = added.add(center, radius, joules, Falloff::Gaussian);
            touched.extend(deposit.cells.iter().map(|cell| (cell.i, cell.j)));
            self.stats.energy_j += joules;
            self.stats.firing_s += seconds / f64::from(steps);
            deposits.push(LayerOp::AddDose { center, radius_mm: radius, joules, falloff: Falloff::Gaussian });
        }
        if deposits.is_empty() {
            if !self.warned_no_material {
                self.warned_no_material = true;
                self.warn(warnings::LASER_NO_MATERIAL, "beam on with no material below".to_owned(), out);
            }
            return;
        }
        self.warned_no_material = false;
        if worst_spot > 1.5 {
            self.warn(
                warnings::LASER_OUT_OF_FOCUS,
                format!("spot {worst_spot:.1} times its focused size at the surface"),
                out,
            );
        }
        let (mut cells, mut depths) = (Vec::new(), Vec::new());
        for (i, j) in touched {
            let cell = CellRef { i, j };
            let center = existing.cell_center(cell);
            let Some(surface) = workpiece.surface_below(center.x, center.y, top) else { continue };
            let Some(response) = workpiece
                .material_at(center.extend(surface - 1e-4))
                .and_then(|id| self.materials.get(MaterialId(id)))
                .and_then(LaserResponse::of_material)
            else {
                continue;
            };
            let before = f64::from(existing.dose(cell));
            let depth = response.depth_mm(before + f64::from(added.dose(cell))) - response.depth_mm(before);
            if depth > 1e-6 {
                cells.push(cell);
                depths.push(depth as f32);
            }
        }
        if !cells.is_empty() {
            deposits.push(LayerOp::AblateColumns { cells, depth_mm: depths, material_filter: None });
        }
        let token = EditToken {
            process,
            segment_id: segment.id,
            assembly_id: segment.assembly_id.clone(),
            tool: segment.tool.clone(),
            t0: segment.t0,
            t1: segment.t1,
            path_mm: length,
            rpm: 0.0,
            tip_part_mm: None,
        };
        out.edits.extend(
            deposits
                .into_iter()
                .map(|op| PendingEdit { token: token.clone(), op: EditOp::LayerOp { layer: op } }),
        );
    }

    fn on_edit_report(
        &mut self,
        _token: &EditToken,
        report: &EditReport,
        _workpiece: &dyn WorkpieceQuery,
        _out: &mut ProcessOutput,
    ) {
        self.stats.removed_mm3 += report.removed_volume_mm3;
    }

    fn on_reset(&mut self) {
        self.stats = LaserStats::default();
        self.stationary_s = 0.0;
        self.warned_no_material = false;
        self.warned_stationary = false;
        self.warned_rapid = false;
    }

    fn stats_json(&self) -> serde_json::Value {
        serde_json::json!({
            "energy_j": self.stats.energy_j,
            "removed_mm3": self.stats.removed_mm3,
            "firing_s": self.stats.firing_s,
        })
    }
}
