//! Non-solid layers (spec 04 4.14, plan 04 WP-28): the laser dose layer and the plotter layer, kept beside the
//! dexel sets and versioned the same way. They are edited by [`LayerOp`]s; `AblateColumns` is the one layer
//! operation that changes the solid, and it does so through logged `SubtractBox` edits (one per cell column), so
//! the op log and the ray oracle stay the only truth for the dexels.
pub mod dose;
pub mod plotter;

pub use dose::{DoseLayer, DoseTile, Falloff, DOSE_TILE_EDGE};
pub use plotter::{PenStyle, PlotterLayer, Sheet, Stroke, DEFAULT_MAX_POINTS_PER_SHEET, STROKE_TOLERANCE_MM};

use glam::DVec2;
use serde::{Deserialize, Serialize};

/// Which layer a layer tile belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LayerKind {
    /// Laser dose, J/mm².
    Dose,
}

impl LayerKind {
    /// Wire axis value in `SBTL` headers (spec 04 4.23.1: 3 is the dose layer).
    #[must_use]
    pub fn wire(self) -> u8 {
        match self {
            Self::Dose => 3,
        }
    }
}

/// A layer tile: `DOSE_TILE_EDGE` x `DOSE_TILE_EDGE` cells of the XY layer lattice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LayerTileId {
    /// Layer.
    pub layer: LayerKind,
    /// Tile index along X.
    pub u: i32,
    /// Tile index along Y.
    pub v: i32,
}

/// One cell of the dose lattice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CellRef {
    /// Cell index along X.
    pub i: u32,
    /// Cell index along Y.
    pub j: u32,
}

/// A layer operation (spec 04 4.14, plan 04 WP-28).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LayerOp {
    /// Adds `joules` of energy around `center` (part frame XY, mm) with a normalized footprint of `radius_mm`.
    AddDose {
        /// Footprint centre.
        center: DVec2,
        /// Footprint radius, mm (the Gaussian's 2 sigma; the uniform disc's radius).
        radius_mm: f64,
        /// Energy, J.
        joules: f64,
        /// Footprint shape.
        falloff: Falloff,
    },
    /// Removes `depth_mm[k]` from the top of the column of `cells[k]` (only where the top material is
    /// `material_filter`, when given).
    AblateColumns {
        /// Cells.
        cells: Vec<CellRef>,
        /// Depth per cell, mm.
        depth_mm: Vec<f32>,
        /// Only ablate this material.
        material_filter: Option<crate::types::MaterialId>,
    },
    /// Clears the dose layer.
    ClearDose,
    /// Appends points to the open stroke of `sheet` (`pen_down`), or ends it (`!pen_down`).
    PlotAppend {
        /// Sheet.
        sheet: u8,
        /// Pen.
        pen: PenStyle,
        /// Points, part frame, mm.
        points: Vec<[f32; 3]>,
        /// Whether the pen touches the sheet.
        pen_down: bool,
    },
    /// Ends the open stroke of `sheet`.
    PlotEndStroke {
        /// Sheet.
        sheet: u8,
    },
    /// Removes every stroke of `sheet`.
    PlotClear {
        /// Sheet.
        sheet: u8,
    },
}

impl LayerOp {
    /// Bytes this op holds (op-log accounting).
    #[must_use]
    pub fn byte_estimate(&self) -> usize {
        match self {
            Self::AblateColumns { cells, depth_mm, .. } => 16 + cells.len() * 8 + depth_mm.len() * 4,
            Self::PlotAppend { points, .. } => 16 + points.len() * 12,
            Self::AddDose { .. } | Self::ClearDose | Self::PlotEndStroke { .. } | Self::PlotClear { .. } => {
                40
            }
        }
    }
}

/// The non-solid layers of a workpiece.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    /// Laser dose.
    pub dose: DoseLayer,
    /// Plotter strokes.
    pub plotter: PlotterLayer,
}
