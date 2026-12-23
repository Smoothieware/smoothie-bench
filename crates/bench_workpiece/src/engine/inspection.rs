//! Read-only inspection queries (plan improve-6 sections 2 and 3): an axis-aligned section sampled at a
//! bounded power-of-two stride, for the current part or for the starting stock (the newest retained `Reset`).
//!
//! Nothing here mutates the workpiece: no tile level changes, no refinement pins, no version bump. Every exact
//! sample goes through the fallible ray oracle, so a dropped log prefix is an error and never a hole.
use super::oracle::{ray_cell, PreparedSweeps};
use super::ray_edit::LayerRay;
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::types::{Axis, Interval};
use glam::DVec3;

/// Longest section side while the gauge is being dragged.
pub const PREVIEW_MAX_SIDE: u32 = 256;
/// Longest section side once the gauge rests.
pub const SETTLED_MAX_SIDE: u32 = 1024;
/// Hard ceiling on section material bytes (1024 squared), checked before any allocation.
pub const MAX_SECTION_BYTES: u64 = 1 << 20;

/// Which state of the stock to inspect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectSource {
    /// The part after the newest committed operation.
    Current,
    /// The shape at the newest retained `Reset` of this epoch.
    Baseline,
}

/// How much work a section may cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectQuality {
    /// At most 256 samples on the longest side; current samples may come from committed coarse rays.
    Preview,
    /// At most 1024 samples on the longest side; every sample is exact at its ray.
    Settled,
}

/// The operation range an inspection answer describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cutoff {
    /// Index of the operation that defines the starting stock: the newest `Reset`, or the import point of
    /// an imported part when that is newer.
    pub reset_op: u64,
    /// Inclusive index of the newest operation the answer includes.
    pub cutoff_op: u64,
}

/// Why an inspection could not be answered. Missing history is distinct from an empty part.
#[derive(Debug)]
pub enum InspectError {
    /// The edit history needed for the starting stock is absent or was dropped.
    HistoryUnavailable(String),
    /// The request would exceed the inspection memory or work budget.
    Budget(String),
    /// The owner gave up on the request between two rows.
    Cancelled,
    /// Validation or engine failure.
    Workpiece(WorkpieceError),
}

impl InspectError {
    /// The stable code of this failure.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            InspectError::HistoryUnavailable(_) => "INSPECT_BASELINE_UNAVAILABLE",
            InspectError::Budget(_) => "INSPECT_BUDGET_EXCEEDED",
            InspectError::Cancelled => "INSPECT_CANCELLED",
            InspectError::Workpiece(error) => error.code(),
        }
    }
}

impl std::fmt::Display for InspectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InspectError::HistoryUnavailable(why) | InspectError::Budget(why) => {
                write!(f, "{}: {why}", self.code())
            }
            InspectError::Cancelled => write!(f, "{}: the request was withdrawn", self.code()),
            InspectError::Workpiece(error) => write!(f, "{error}"),
        }
    }
}

impl From<WorkpieceError> for InspectError {
    fn from(error: WorkpieceError) -> Self {
        match error {
            WorkpieceError::LogTruncated(why) => InspectError::HistoryUnavailable(why),
            WorkpieceError::MemoryLimit(bytes) => {
                InspectError::Budget(format!("{bytes} bytes exceed the inspection memory limit"))
            }
            other => InspectError::Workpiece(other),
        }
    }
}

/// One measured section, in the workpiece's own lattice frame (the host adds the stock origin once).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionGrid {
    /// Normal axis.
    pub axis: Axis,
    /// The coordinate actually sampled along the normal, mm (may differ from the request at the upper bound).
    pub coordinate_mm: f64,
    /// Centre of sample (0, 0), mm.
    pub first_center: DVec3,
    /// Step from one column to the next, mm.
    pub step_u: DVec3,
    /// Step from one row to the next, mm.
    pub step_v: DVec3,
    /// Lattice rays between neighbouring samples (a power of two).
    pub stride: u32,
    /// Distance between neighbouring samples, mm.
    pub spacing_mm: f64,
    /// Samples per row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Row-major material ids, zero for air.
    pub material_ids: Vec<u8>,
    /// The operations this section shows.
    pub cutoff: Cutoff,
    /// Every sample was evaluated at full resolution at its ray.
    pub exact: bool,
}

/// The material of `ray` at `position` under the engine's half-open rule (`lo <= p < hi`).
#[must_use]
pub fn material_at(ray: &[Interval], position: f32) -> u8 {
    let index = ray.partition_point(|iv| iv.hi <= position);
    ray.get(index).filter(|iv| iv.contains(position)).map_or(0, |iv| iv.material)
}

/// The smallest power-of-two stride that keeps both sides at or below `max_side`.
///
/// # Errors
/// The stride would overflow.
pub fn section_stride(columns: u32, rows: u32, max_side: u32) -> Result<u32, InspectError> {
    let mut stride = 1_u32;
    while columns.div_ceil(stride) > max_side || rows.div_ceil(stride) > max_side {
        stride =
            stride.checked_mul(2).ok_or_else(|| InspectError::Budget("section stride overflow".into()))?;
    }
    Ok(stride)
}

impl TriDexelWorkpiece {
    /// Captures the immutable stock inputs for off-thread inspection. Tile and sealed log
    /// contents are shared, while small mutable lookup tables are copied.
    ///
    /// # Errors
    /// The snapshot lookup tables exceed the owner-thread copy budget.
    pub fn inspection_snapshot(&self, include_tiles: bool) -> Result<Self, InspectError> {
        use super::{ChangeJournal, InitialShape};
        const COPY_BUDGET: usize = 2 << 20;
        let busy = || InspectError::Budget("the inspection snapshot exceeds its copy budget".into());
        let tiles = if include_tiles { self.tiles.len() } else { 0 };
        let levels = self.levels.exceptions().count();
        let metadata = self.index.snapshot_bytes() + 128 * (tiles + levels);
        let budget = COPY_BUDGET.checked_sub(metadata).ok_or_else(busy)?;
        let ops = self.ops.inspection_snapshot(budget).ok_or_else(busy)?;
        let mut cfg = self.cfg.clone();
        cfg.initial = InitialShape::Empty;
        Ok(Self {
            cfg,
            dims: self.dims,
            tiles: if include_tiles { self.tiles.clone() } else { Default::default() },
            precision: None,
            ops,
            has_oracle_history: self.has_oracle_history,
            imported_at_op: self.imported_at_op,
            index: self.index.clone(),
            levels: self.levels.clone(),
            materials: self.materials.clone(),
            level_epoch: self.level_epoch,
            version: self.version,
            journal: ChangeJournal::new(self.journal.epoch(), 1),
            tags: Default::default(),
            pool: None,
            notes: Vec::new(),
            confirm: Default::default(),
            layers: Default::default(),
        })
    }

    /// The operation range of a current or starting-stock answer, captured now.
    ///
    /// # Errors
    /// `HistoryUnavailable` when the log is empty, the stock was imported without history, or the newest
    /// reset was dropped.
    pub fn inspection_cutoff(&self) -> Result<Cutoff, InspectError> {
        let count = self.ops.len() as u64;
        let Some(cutoff_op) = count.checked_sub(1) else {
            return Err(InspectError::HistoryUnavailable("the workpiece has no operation log".into()));
        };
        if !self.has_oracle_history {
            return Err(InspectError::HistoryUnavailable(
                "the stock was loaded without its edit history".into(),
            ));
        }
        let reset_op = self.ops.last_reset_at_or_before(cutoff_op);
        if self.ops.truncated_before().is_some_and(|first| reset_op < first) {
            return Err(InspectError::HistoryUnavailable(format!(
                "the starting stock (operation {reset_op}) was dropped from the log"
            )));
        }
        let start = match self.imported_at_op {
            Some(imported) if imported <= cutoff_op => imported.max(reset_op),
            _ => reset_op,
        };
        Ok(Cutoff { reset_op: start, cutoff_op })
    }

    /// Sample the plane normal to `axis` at lattice-frame coordinate `position_mm`. The request is clamped into
    /// the stock: below the lower bound to the bound, at or above the upper bound to the last representable
    /// coordinate inside it, and the coordinate actually used is returned. `cancelled` is polled between rows.
    ///
    /// # Errors
    /// Non-finite coordinate, missing history, budget exceeded or cancellation.
    pub fn section(
        &self,
        axis: Axis,
        position_mm: f64,
        source: InspectSource,
        quality: InspectQuality,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<SectionGrid, InspectError> {
        if !position_mm.is_finite() {
            return Err(WorkpieceError::BoundsTooLarge("section coordinate must be finite".into()).into());
        }
        let (cutoff, unavailable_history) = match (source, self.inspection_cutoff()) {
            (_, Ok(cutoff)) => (cutoff, None),
            // The current part never needs history unless a coarse cell must be reconstructed.
            (InspectSource::Current, Err(InspectError::HistoryUnavailable(reason))) => {
                let last = (self.ops.len() as u64).saturating_sub(1);
                (Cutoff { reset_op: last, cutoff_op: last }, Some(reason))
            }
            (_, Err(error)) => return Err(error),
        };
        let dims = *self.dims();
        let (columns, rows) = dims.ray_counts(axis, 0);
        let max_side = match quality {
            InspectQuality::Preview => PREVIEW_MAX_SIDE,
            InspectQuality::Settled => SETTLED_MAX_SIDE,
        };
        let stride = section_stride(columns, rows, max_side)?;
        let (width, height) = (columns.div_ceil(stride), rows.div_ceil(stride));
        let bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| InspectError::Budget("section size overflow".into()))?;
        if bytes > MAX_SECTION_BYTES.min(self.config().max_memory_bytes) {
            return Err(InspectError::Budget(format!("{bytes} section bytes exceed the limit")));
        }
        let size = usize::try_from(bytes).map_err(|_| InspectError::Budget("section size".into()))?;
        let mut material_ids = Vec::new();
        material_ids
            .try_reserve_exact(size)
            .map_err(|_| InspectError::Budget("section allocation".into()))?;

        let along = clamp_inside(position_mm - dims.origin_along(axis), dims.extent_along(axis));
        let layer = dims.layer_of(axis, f64::from(along));
        let mut sweeps = PreparedSweeps::new();
        let mut exact = true;
        for row in 0..height {
            if cancelled() {
                return Err(InspectError::Cancelled);
            }
            for column in 0..width {
                let (a, b) = (column * stride, row * stride);
                let cell = ray_cell(axis, 0, a, b, layer);
                let level = self.level_of(cell);
                let sample = match (source, quality) {
                    (InspectSource::Current, _) if level == 0 => {
                        self.committed_material(axis, 0, a, b, layer, along)
                    }
                    (InspectSource::Current, InspectQuality::Preview) if level > 0 => {
                        exact = false;
                        let shift = u32::try_from(level).unwrap_or(0);
                        self.committed_material(axis, level, a >> shift, b >> shift, layer, along)
                    }
                    // Coarse cells at settled quality and precision cells (finer than level 0) replay the log.
                    (InspectSource::Current, _) => {
                        if let Some(reason) = unavailable_history.as_ref() {
                            return Err(InspectError::HistoryUnavailable(reason.clone()));
                        }
                        let ray = LayerRay::new(&dims, axis, 0, a, b, layer);
                        material_at(
                            &self.evaluate_layer_ray(&ray, cell, cutoff.cutoff_op, &mut sweeps)?,
                            along,
                        )
                    }
                    (InspectSource::Baseline, _) => {
                        let ray = LayerRay::new(&dims, axis, 0, a, b, layer);
                        material_at(
                            &self.evaluate_layer_ray(&ray, cell, cutoff.reset_op, &mut sweeps)?,
                            along,
                        )
                    }
                };
                material_ids.push(sample);
            }
        }
        let (pa, pb) = axis.plane_axes();
        let (first_a, first_b) = dims.ray_position(axis, 0, 0, 0);
        let spacing_mm = dims.pitch * f64::from(stride);
        let coordinate_mm = dims.origin_along(axis) + f64::from(along);
        let first_center = unit(axis) * coordinate_mm + unit(pa) * first_a + unit(pb) * first_b;
        let cutoff = match source {
            InspectSource::Current => cutoff,
            InspectSource::Baseline => Cutoff { reset_op: cutoff.reset_op, cutoff_op: cutoff.reset_op },
        };
        Ok(SectionGrid {
            axis,
            coordinate_mm,
            first_center,
            step_u: unit(pa) * spacing_mm,
            step_v: unit(pb) * spacing_mm,
            stride,
            spacing_mm,
            width,
            height,
            material_ids,
            cutoff,
            exact,
        })
    }

    fn committed_material(&self, axis: Axis, level: i8, a: u32, b: u32, layer: i32, along: f32) -> u8 {
        let (id, index) = self.dims().tile_of_ray(axis, level, a, b, layer);
        self.tile(&id)
            .and_then(|tile| crate::tile::TileView::ray(tile, index))
            .map_or(0, |ray| material_at(ray, along))
    }
}

/// Clamp a coordinate measured from the lattice origin into `[0, extent)` in the interval scalar type.
#[must_use]
pub fn clamp_inside(along: f64, extent: f64) -> f32 {
    let top = extent as f32;
    let value = along.clamp(0.0, extent) as f32;
    if value < top {
        return value;
    }
    // One representable step below the upper bound, still inside the solid domain.
    let inside = f32::from_bits(top.to_bits().saturating_sub(1));
    inside.max(0.0)
}

fn unit(axis: Axis) -> DVec3 {
    match axis {
        Axis::X => DVec3::X,
        Axis::Y => DVec3::Y,
        Axis::Z => DVec3::Z,
    }
}
