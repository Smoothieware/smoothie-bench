//! Edit dispatch (plan 04 WP-15, plan 12 AR-03): every op is validated, appended to the op log and listed in
//! the cell index, then applied by the level-aware tile passes of `pass.rs`.
use super::pass::{run_op, PassCtx};
use super::{check_shape, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::journal::{ChangeKind, ChangeSource};
use crate::ops::{EditOp, EditReport};
use crate::sweep::plan_substeps;
use crate::types::TileId;
use bench_types::SimTime;
use std::sync::Arc;

impl TriDexelWorkpiece {
    /// Applies one op at `time` on behalf of `source` (spec 04 4.10). The op is logged first.
    pub fn apply(
        &mut self,
        op: &EditOp,
        time: SimTime,
        source: &ChangeSource,
    ) -> Result<EditReport, WorkpieceError> {
        let started = std::time::Instant::now();
        let unimplemented = |code: &'static str, what: &str| WorkpieceError::Unimplemented {
            code,
            message: format!("{what} is not implemented yet (spec 04, deferred after M3)"),
        };
        match op {
            EditOp::Refixture { .. } => {
                return Err(unimplemented("WP_REFIXTURE_UNIMPLEMENTED", "refixturing"))
            }
            EditOp::LayerOp { layer } => return self.apply_layer(layer, time, source),
            EditOp::DeleteConnectedBody { seed } => {
                let boxes = self.flood_boxes(*seed)?;
                if boxes.is_empty() {
                    return Ok(EditReport { new_version: self.version, ..EditReport::default() });
                }
                return self.apply(&EditOp::SubtractBoxes { boxes }, time, source);
            }
            EditOp::Reset { shape } => check_shape(&self.cfg, shape)?,
            EditOp::Add { params, .. } => self.cfg.materials.check(params.material)?,
            EditOp::AddBox { material, .. } => self.cfg.materials.check(*material)?,
            EditOp::Subtract { .. } | EditOp::SubtractBox { .. } | EditOp::SubtractBoxes { .. } => {}
        }
        if let EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } = op {
            sweep.body.validate()?;
            let path = &sweep.path;
            let length = sweep.body.bounding_radius();
            plan_substeps(&path.start, &path.end, path.max_substep_mm, self.dims.pitch, length)?;
        }
        let logged = Arc::new(op.clone());
        let level = self.levels.default_level();
        let mut report = EditReport {
            op_index: self.ops.len() as u64,
            level_range: (level, level),
            ..EditReport::default()
        };
        if let EditOp::Reset { shape } = op {
            let op_index = self.log_op(logged, None, None, time);
            self.has_oracle_history = true;
            report.op_index = op_index;
            let old: Vec<TileId> = self.tiles.keys().copied().collect();
            self.tiles = self.build(shape);
            let mut tiles: Vec<TileId> = old.into_iter().chain(self.tiles.keys().copied()).collect();
            tiles.sort_unstable();
            tiles.dedup();
            let version = self.journal_edit(ChangeKind::Reset, Vec::new(), time, source.clone());
            for tile in self.tiles.values_mut() {
                let tile = Arc::make_mut(tile);
                tile.version = version;
                tile.applied_op_index = op_index;
            }
            report.changed_tiles = tiles;
            report.new_version = version;
            report.elapsed_micros = started.elapsed().as_micros() as u64;
            #[cfg(debug_assertions)]
            self.debug_validate_edit();
            return Ok(report);
        }
        let ctx = PassCtx {
            dims: &self.dims,
            levels: &self.levels,
            only_cell: None,
            max_len: usize::from(self.cfg.max_intervals_per_ray),
            pool: self.pool.as_deref(),
            version: self.version,
        };
        let result = run_op(&ctx, op, &mut self.tiles)?;
        let op_index = self.log_op(logged, result.cells.as_deref(), result.bbox, time);
        report.op_index = op_index;
        report.clipped = result.clipped;
        report.removed_volume_mm3 = result.removed_um3 as f64 * 1e-9;
        report.added_volume_mm3 = result.added_um3 as f64 * 1e-9;
        report.max_depth_below_surface_mm = result.depth;
        report.rays_touched = result.rays_touched;
        report.partial = result.partial;
        if let Some(range) = result.level_range {
            report.level_range = range;
        }
        if result.changed.is_empty() {
            report.new_version = self.version;
        } else {
            let version = self.journal_edit(ChangeKind::Edit, result.changed.clone(), time, source.clone());
            for id in &result.changed {
                if let Some(tile) = self.tiles.get_mut(id) {
                    let tile = Arc::make_mut(tile);
                    tile.version = version;
                    tile.applied_op_index = op_index;
                }
            }
            report.new_version = version;
        }
        report.changed_tiles = result.changed;
        report.elapsed_micros = started.elapsed().as_micros() as u64;
        #[cfg(debug_assertions)]
        self.debug_validate_edit();
        Ok(report)
    }

    #[cfg(debug_assertions)]
    fn debug_validate_edit(&self) {
        let report = crate::validate::validate(self, crate::validate::ValidationLevel::Cheap);
        debug_assert!(report.ok(), "workpiece invariants after edit: {:?}", report.ray_errors);
    }

    /// Applies ops in order; stops at the first error (earlier ops stay applied).
    pub fn apply_batch(
        &mut self,
        ops: &[EditOp],
        time: SimTime,
        source: &ChangeSource,
    ) -> Result<Vec<EditReport>, WorkpieceError> {
        ops.iter().map(|op| self.apply(op, time, source)).collect()
    }
}
