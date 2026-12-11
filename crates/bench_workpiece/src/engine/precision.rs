//! Frozen oracle jobs for sparse precision-window tiles. The regular lattice remains authoritative.
use super::levels::finish_tile;
use super::oracle::{oracle_step, PreparedSweeps};
use super::ray_edit::LayerRay;
use super::{build_tile, fresh_tile, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::journal::{ChangeKind, ChangeSource};
use crate::lattice::LatticeDims;
use crate::ops::{EditOp, InitialShape};
use crate::resolution::geometry::cell_of_tile;
use crate::resolution::precision::{PrecisionPlan, PrecisionRequest, MIN_PRECISION_LEVEL};
use crate::stamp::Ranges;
use crate::tile::{Tile, TileState};
use crate::types::{Axis, CellId, Interval, IntervalBuf, TileId};
use bench_types::SimTime;
use glam::DVec3;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

type IndexedOp = (u64, Arc<EditOp>);

/// Geometry and an immutable op-log prefix for computing the overlay off the simulation thread.
#[derive(Debug)]
pub struct PrecisionJob {
    plan: PrecisionPlan,
    scope: Scope,
    reset: IndexedOp,
    cell_ops: BTreeMap<CellId, Vec<IndexedOp>>,
    max_intervals: usize,
}

/// Identity of the base workpiece when the job was prepared.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scope {
    dims: LatticeDims,
    epoch: u32,
    version: u64,
    through_op: u64,
    level_epoch: u64,
}

/// Exact stock samples for the complete replacement. Empty leaves remain in the coverage plan.
#[derive(Debug)]
pub struct PrecisionTiles {
    scope: Scope,
    plan: PrecisionPlan,
    tiles: BTreeMap<TileId, Tile>,
    tile_bytes: usize,
}

impl PrecisionTiles {
    /// Per-engine-tile coverage of the completed job.
    #[must_use]
    pub fn plan(&self) -> &PrecisionPlan {
        &self.plan
    }

    /// Material tiles. A covered leaf without a tile was proven empty by the oracle.
    #[must_use]
    pub fn tiles(&self) -> &BTreeMap<TileId, Tile> {
        &self.tiles
    }

    /// Estimated tile payload bytes of the completed job.
    #[must_use]
    pub fn tile_bytes(&self) -> usize {
        self.tile_bytes
    }

    /// Whether this result describes the currently active stock and base lattice.
    #[must_use]
    pub fn is_current(&self, workpiece: &TriDexelWorkpiece) -> bool {
        self.scope == workpiece.precision_scope()
    }

    pub(super) fn extend_changed_tiles(&self, changed: &mut Vec<TileId>) {
        changed.extend(self.plan.leaves().chain(self.plan.replaced()));
        changed.sort_unstable();
        changed.dedup();
    }
}

impl TriDexelWorkpiece {
    /// Prepares the current sparse replacement. An empty plan needs no worker or oracle history.
    pub fn prepare_precision_window(
        &self,
        request: PrecisionRequest,
    ) -> Result<Option<PrecisionJob>, WorkpieceError> {
        self.prepare_precision_windows(&[request], request.ray_limit)
    }

    /// Prepares the union of precision interests in one immutable edit-log scope.
    pub fn prepare_precision_windows(
        &self,
        requests: &[PrecisionRequest],
        ray_limit: usize,
    ) -> Result<Option<PrecisionJob>, WorkpieceError> {
        let plan = PrecisionPlan::build_many(&self.dims, &self.levels, requests, ray_limit);
        if plan.rays() == 0 {
            return Ok(None);
        }
        let scope = self.precision_scope();
        let start = self.ops.last_reset_at_or_before(scope.through_op);
        let reset = self.ops.op(start);
        let Some(reset) =
            reset.filter(|op| matches!(op.as_ref(), EditOp::Reset { .. }) && self.has_oracle_history)
        else {
            return Err(WorkpieceError::LogTruncated(format!("precision window needs reset op {start}")));
        };
        let mut cell_ops = BTreeMap::new();
        for cell in plan.leaves().map(|id| cell_of_tile(&id)) {
            if let std::collections::btree_map::Entry::Vacant(entry) = cell_ops.entry(cell) {
                let mut ops = Vec::new();
                for index in self.index.ops(cell, Some(start), scope.through_op) {
                    let op = self.ops.op(index).ok_or_else(|| {
                        WorkpieceError::LogTruncated(format!("precision window needs op {index}"))
                    })?;
                    ops.push((index, op));
                }
                entry.insert(ops);
            }
        }
        Ok(Some(PrecisionJob {
            plan,
            scope,
            reset: (start, reset),
            cell_ops,
            max_intervals: usize::from(self.cfg.max_intervals_per_ray),
        }))
    }

    /// Atomically changes the visible lattice. A stale result cannot hide the active base tiles.
    pub fn finish_precision_window(
        &mut self,
        result: PrecisionTiles,
        time: SimTime,
    ) -> Result<u64, WorkpieceError> {
        if !result.is_current(self) {
            return Err(WorkpieceError::RefineStale("stock changed while its precision window ran".into()));
        }
        let mut result = result;
        let mut changed = Vec::new();
        if let Some(previous) = &self.precision {
            previous.extend_changed_tiles(&mut changed);
        }
        result.extend_changed_tiles(&mut changed);
        let version =
            self.journal_change(ChangeKind::PrecisionWindowChanged, changed, time, ChangeSource::Planner);
        result.scope.version = version;
        for tile in result.tiles.values_mut() {
            tile.version = version;
        }
        self.precision = Some(result);
        Ok(version)
    }

    /// Retires the overlay and restores the underlying published keys.
    pub fn retire_precision_window(&mut self, time: SimTime) -> bool {
        let Some(window) = self.precision.take() else { return false };
        let mut changed = Vec::new();
        window.extend_changed_tiles(&mut changed);
        self.journal_change(ChangeKind::PrecisionWindowChanged, changed, time, ChangeSource::Planner);
        true
    }

    /// Complete precision-window result committed for display, if any.
    #[must_use]
    pub fn precision_window(&self) -> Option<&PrecisionTiles> {
        self.precision.as_ref()
    }

    /// Estimates a display normal where committed, same-level precision rays surround a contact.
    /// The reference selects the exposed side and best-conditioned ray axis.
    #[must_use]
    pub fn precision_surface_normal(&self, point: DVec3, reference: DVec3) -> Option<DVec3> {
        let window = self.precision.as_ref()?;
        let point = point - self.dims.origin;
        if !point.is_finite() || !reference.is_finite() {
            return None;
        }
        let mut axes = Axis::ALL;
        axes.sort_by(|a, b| b.coord(reference).abs().total_cmp(&a.coord(reference).abs()));
        for level in MIN_PRECISION_LEVEL..0 {
            for axis in axes {
                if axis.coord(reference).abs() < 0.5 {
                    continue;
                }
                if let Some(normal) = display_normal(window, &self.dims, point, reference, axis, level) {
                    return Some(normal);
                }
            }
        }
        None
    }

    /// Every published tile, including oracle-confirmed empty leaves inside the precision window.
    pub fn display_tile_ids(&self) -> impl Iterator<Item = TileId> + '_ {
        let base = self
            .tiles
            .keys()
            .copied()
            .filter(|id| self.precision.as_ref().is_none_or(|window| !window.plan.replaces(id)));
        base.chain(self.precision.iter().flat_map(|window| window.plan.leaves()))
    }

    /// Material or explicitly proven empty coverage for a published key. Base queries use `tile`.
    #[must_use]
    pub fn display_tile(&self, id: &TileId) -> Option<Cow<'_, Tile>> {
        if let Some(window) = &self.precision {
            if window.plan.replaces(id) {
                return None;
            }
            if window.plan.contains(id) {
                return Some(window.tiles.get(id).map_or_else(
                    || Cow::Owned(fresh_tile(&self.dims, *id, None, window.scope.version)),
                    Cow::Borrowed,
                ));
            }
        }
        self.tile(id).map(Cow::Borrowed)
    }

    fn precision_scope(&self) -> Scope {
        Scope {
            dims: self.dims,
            epoch: self.journal.epoch(),
            version: self.version,
            through_op: (self.ops.len() as u64).saturating_sub(1),
            level_epoch: self.level_epoch,
        }
    }
}

#[allow(clippy::float_cmp)] // Exact: the layer edge is compared in the f32 form it is stored in.
fn display_normal(
    window: &PrecisionTiles,
    dims: &LatticeDims,
    point: DVec3,
    reference: DVec3,
    axis: Axis,
    level: i8,
) -> Option<DVec3> {
    let pitch = dims.pitch_at(level);
    let (a, b) = axis.plane_axes();
    let [u, v] = [a, b].map(|plane| (plane.coord(point) / pitch).round() as i32);
    let (nu, nv) = dims.ray_counts(axis, level);
    let along = axis.coord(point);
    let layer = dims.layer_of(axis, along);
    let sign = axis.coord(reference).signum();
    let edge = |u: i32, v: i32, desired: f64, slack: f64| {
        if u < 0 || v < 0 || u as u32 >= nu || v as u32 >= nv {
            return None;
        }
        // A ray in this layer can be near the boundary but never receives a synthetic sample from a base tile.
        let (key, index) = dims.tile_of_ray(axis, level, u as u32, v as u32, layer);
        let tile = window.tiles.get(&key)?;
        let intervals: &[Interval] = match &tile.state {
            TileState::Uniform(interval) => interval.as_slice(),
            TileState::Dense(dense) => dense.ray(index),
        };
        let (lo, hi) = dims.layer_bounds(layer);
        let layer_edge = if sign > 0.0 { hi } else { lo };
        let is_interior_layer_edge = if sign > 0.0 { layer + 1 < dims.layers(axis) } else { layer > 0 };
        intervals
            .iter()
            .map(|interval| f64::from(if sign > 0.0 { interval.hi } else { interval.lo }))
            .filter(|value| {
                (value - desired).abs() <= slack
                    && !(is_interior_layer_edge && *value == f64::from(layer_edge as f32))
            })
            .min_by(|a, b| (a - desired).abs().total_cmp(&(b - desired).abs()))
    };
    let centre = edge(u, v, along, 2.0 * pitch)?;
    let slope = |du, dv, plane: Axis| {
        let expected = -plane.coord(reference) / axis.coord(reference) * pitch;
        let below = edge(u - du, v - dv, centre - expected, pitch);
        let above = edge(u + du, v + dv, centre + expected, pitch);
        match (below, above) {
            (Some(lower), Some(upper)) => Some((upper - lower) / (2.0 * pitch)),
            (Some(lower), None) => Some((centre - lower) / pitch),
            (None, Some(upper)) => Some((upper - centre) / pitch),
            (None, None) => None,
        }
    };
    let normal = axis.unit() - slope(1, 0, a)? * a.unit() - slope(0, 1, b)? * b.unit();
    (sign * normal).try_normalize()
}

impl PrecisionJob {
    /// Materializes the replacement up to a tile byte limit. A rejected job exposes no partial coverage.
    pub fn run(self, tile_byte_limit: usize) -> Result<PrecisionTiles, WorkpieceError> {
        let mut leaves = BTreeMap::<CellId, Vec<TileId>>::new();
        for id in self.plan.leaves() {
            leaves.entry(cell_of_tile(&id)).or_default().push(id);
        }
        let mut tiles = BTreeMap::new();
        let mut tile_bytes = 0usize;
        for (cell, ids) in leaves {
            let mut sweeps = PreparedSweeps::new();
            for id in ids {
                let ops = &self.cell_ops[&cell];
                let tile = if let EditOp::Reset { shape } = self.reset.1.as_ref() {
                    if ops.is_empty() && matches!(shape, InitialShape::Empty) {
                        None
                    } else if ops.is_empty() {
                        build_tile(&self.scope.dims, shape, id, self.scope.version)
                    } else {
                        Some(self.evaluate_tile(id, ops, &mut sweeps)?)
                    }
                } else {
                    return Err(WorkpieceError::LogTruncated("precision window reset op is missing".into()));
                };
                let Some(mut tile) = tile else { continue };
                if tile.live_intervals() == 0 {
                    continue;
                }
                tile.applied_op_index = self.scope.through_op;
                tile_bytes = tile_bytes.saturating_add(tile.byte_size());
                if tile_bytes > tile_byte_limit {
                    return Err(WorkpieceError::MemoryLimit(tile_bytes as u64));
                }
                tiles.insert(id, tile);
            }
        }
        Ok(PrecisionTiles { scope: self.scope, plan: self.plan, tiles, tile_bytes })
    }

    fn evaluate_tile(
        &self,
        id: TileId,
        ops: &[IndexedOp],
        sweeps: &mut PreparedSweeps,
    ) -> Result<Tile, WorkpieceError> {
        let dims = &self.scope.dims;
        let mut tile = fresh_tile(dims, id, None, self.scope.version);
        tile.applied_op_index = self.scope.through_op;
        tile.ensure_dense();
        if let TileState::Dense(dense) = &mut tile.state {
            let mut ranges = Ranges::new();
            let mut data = IntervalBuf::new();
            for index in 0..dense.heads.len() {
                if !dense.heads[index].present() {
                    continue;
                }
                let (a, b) = LatticeDims::ray_of_tile(&id, index);
                let ray = LayerRay::new(dims, id.axis, id.level, a, b, id.w);
                data.clear();
                for (index, op) in std::iter::once(&self.reset).chain(ops) {
                    oracle_step(dims, op, &ray, &mut ranges, &mut data, *index, sweeps);
                }
                dense.write_ray(index, &data, self.max_intervals)?;
            }
        }
        finish_tile(&mut tile);
        Ok(tile)
    }
}
