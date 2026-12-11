//! Layer edits on the workpiece (spec 04 4.14, plan 04 WP-28). Dose and plotter ops change only the layers and
//! are journaled as `LayerEdit`; `AblateColumns` turns each cell column into one logged `SubtractBox` from the
//! top of the column's top interval down `depth_mm`, so the op log and the ray oracle stay the truth for the
//! dexels (the layer op itself is not in the op log).
//!
//! The dose lattice is centred on the Z rays: cell `(i, j)` is the square of side `layer_pitch` around the Z ray
//! `(i, j)` when the layer pitch equals the workpiece pitch, so a column's box never touches a neighbour's ray.
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::journal::{ChangeKind, ChangeSource};
use crate::layers::{DoseLayer, LayerOp, Layers};
use crate::ops::{EditOp, EditReport};
use bench_types::SimTime;
use glam::{DVec2, DVec3};

/// Margin above the column top so the box always reaches past it, mm.
const TOP_MARGIN_MM: f64 = 1e-3;

impl TriDexelWorkpiece {
    /// The non-solid layers.
    #[must_use]
    pub fn layers(&self) -> &Layers {
        &self.layers
    }

    pub(crate) fn install_layers(&mut self, layers: Layers) {
        self.layers = layers;
    }

    /// An empty dose layer over the workpiece's XY bounds at the workpiece pitch, centred on the Z rays.
    pub(super) fn new_layers(dims: &crate::lattice::LatticeDims) -> Layers {
        let p = dims.pitch;
        let origin = DVec2::new(dims.origin.x, dims.origin.y) - p / 2.0;
        let size = dims.extent.truncate() + p;
        Layers { dose: DoseLayer::new(origin, size, p), ..Layers::default() }
    }

    /// Applies a layer op (see the module documentation). The report lists the dexel tiles `AblateColumns`
    /// changed and the removed volume; for the other ops only `new_version` is set.
    pub fn apply_layer(
        &mut self,
        op: &LayerOp,
        time: SimTime,
        source: &ChangeSource,
    ) -> Result<EditReport, WorkpieceError> {
        let mut report = EditReport { op_index: self.ops.len() as u64, ..EditReport::default() };
        match op {
            LayerOp::AddDose { center, radius_mm, joules, falloff } => {
                if !(joules.is_finite() && radius_mm.is_finite()) || *joules < 0.0 || *radius_mm < 0.0 {
                    return Err(WorkpieceError::LayerOpInvalid(format!(
                        "AddDose needs finite, non-negative energy and radius (got {joules} J, {radius_mm} mm)"
                    )));
                }
                self.layers.dose.add(*center, *radius_mm, *joules, *falloff);
            }
            LayerOp::ClearDose => self.layers.dose.clear(),
            LayerOp::PlotAppend { sheet, pen, points, pen_down } => {
                self.layers.plotter.append(*sheet, *pen, points, *pen_down);
            }
            LayerOp::PlotEndStroke { sheet } => self.layers.plotter.end_stroke(*sheet),
            LayerOp::PlotClear { sheet } => self.layers.plotter.clear(*sheet),
            LayerOp::AblateColumns { cells, depth_mm, material_filter } => {
                if cells.len() != depth_mm.len() {
                    return Err(WorkpieceError::LayerOpInvalid(format!(
                        "AblateColumns has {} cells and {} depths",
                        cells.len(),
                        depth_mm.len()
                    )));
                }
                let half = self.layers.dose.pitch_mm / 2.0;
                for (cell, depth) in cells.iter().zip(depth_mm) {
                    let depth = f64::from(*depth);
                    if depth.is_nan() || depth <= 0.0 {
                        continue;
                    }
                    let c = self.layers.dose.cell_center(*cell);
                    let Some((top, top_material)) = self.top_exact(c.x, c.y)? else { continue };
                    if material_filter.is_some_and(|m| m.0 != top_material) {
                        continue;
                    }
                    let edit = EditOp::SubtractBox {
                        min: DVec3::new(c.x - half, c.y - half, top - depth),
                        max: DVec3::new(c.x + half, c.y + half, top + TOP_MARGIN_MM),
                    };
                    let one = self.apply(&edit, time, source)?;
                    report.removed_volume_mm3 += one.removed_volume_mm3;
                    report.rays_touched += one.rays_touched;
                    report.clipped |= one.clipped;
                    report.partial |= one.partial;
                    report.changed_tiles.extend(one.changed_tiles);
                    report.max_depth_below_surface_mm =
                        report.max_depth_below_surface_mm.max(one.max_depth_below_surface_mm);
                }
                report.changed_tiles.sort_unstable();
                report.changed_tiles.dedup();
            }
        }
        report.new_version = self.journal_edit(ChangeKind::LayerEdit, Vec::new(), time, source.clone());
        Ok(report)
    }
}
