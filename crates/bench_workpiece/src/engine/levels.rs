//! Level changes of one cell (spec 12 12.5 and 12.6, plan 12 AR-07 to AR-09).
//!
//! * Coarsening copies the rays the coarser lattice keeps (ray `(a, b)` at level `k + d` is ray
//!   `(a << d, b << d)` at level `k`), on the simulation thread; it is cheap.
//! * Refinement is prepared on the simulation thread (the reset shape and the cell's ops up to `n0`), run on a
//!   worker ([`LevelJob::run`]) which builds the finer tiles and replays the ops through the same tile passes as
//!   live edits, and swapped in by [`TriDexelWorkpiece::finish_level_change`], which first applies the ops
//!   logged after `n0`. The ray math is level invariant, so retained rays come out bit-identical to the
//!   coarse tiles' rays (test `refine_keeps_existing_rays`).
//!
//! Assumed: refinement replays the cell's ops for every finer ray instead of copying retained rays and
//! evaluating only the new ones, because the replay is the same code as live edits (one path to test) and the
//! retained rays are proven identical. The replay meets PG20 because a level translation is applied as a few
//! merged swept segments (`sweep::SEGMENT_SUBSTEPS`), not one item per substep; plan 12's copy remains an
//! optional further optimisation.
use super::pass::{run_op, PassCtx};
use super::{build_tile, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::journal::{ChangeKind, ChangeSource};
use crate::lattice::LatticeDims;
use crate::ops::{EditOp, InitialShape};
use crate::resolution::geometry::{cell_of_tile, tiles_of_cell, CellLevels, COARSEST_LEVEL, FINEST_LEVEL};
use crate::tile::{Tile, TileState};
use crate::types::{CellId, TileId};
use bench_types::SimTime;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A level change being computed.
#[derive(Debug)]
pub struct LevelJob {
    /// Cell.
    pub cell: CellId,
    /// Level when prepared.
    pub from: i8,
    /// Target level.
    pub to: i8,
    /// Ops up to this index are in the result.
    pub n0: u64,
    level_epoch: u64,
    work: Work,
}

#[derive(Debug)]
enum Work {
    /// Tiles already computed (coarsening).
    Ready(BTreeMap<TileId, Arc<Tile>>),
    /// Refinement input.
    Replay {
        dims: LatticeDims,
        shape: Box<InitialShape>,
        ops: Vec<Arc<EditOp>>,
        max_len: usize,
        version: u64,
    },
}

/// A finished level change, ready to swap.
#[derive(Debug)]
pub struct LevelResult {
    job: LevelJob,
    tiles: BTreeMap<TileId, Arc<Tile>>,
    /// Worker time, µs.
    pub elapsed_us: u64,
}

impl LevelResult {
    /// Cell.
    #[must_use]
    pub fn cell(&self) -> CellId {
        self.job.cell
    }
}

impl LevelJob {
    /// Whether this is a refinement (worker work) rather than a coarsening.
    #[must_use]
    pub fn is_refine(&self) -> bool {
        matches!(self.work, Work::Replay { .. })
    }

    /// Computes the new tiles (call on a worker for refinements). Errors only on a sweep the engine refused at
    /// apply time, which cannot be in the log.
    pub fn run(mut self) -> Result<LevelResult, WorkpieceError> {
        let started = std::time::Instant::now();
        // Take the work out of the job: the result keeps the job, and a retained copy would hold a second
        // reference to every coarsened tile (forcing a deep copy at swap time) or the replay input.
        let work = std::mem::replace(&mut self.work, Work::Ready(BTreeMap::new()));
        let tiles = match work {
            Work::Ready(tiles) => tiles,
            Work::Replay { dims, shape, ops, max_len, version } => {
                let levels = CellLevels::uniform(self.to);
                let mut tiles: BTreeMap<TileId, Arc<Tile>> = tiles_of_cell(&dims, self.cell, self.to)
                    .into_iter()
                    .filter_map(|id| build_tile(&dims, &shape, id, version).map(|t| (id, Arc::new(t))))
                    .collect();
                let ctx = PassCtx {
                    dims: &dims,
                    levels: &levels,
                    only_cell: Some(self.cell),
                    max_len,
                    pool: None,
                    version,
                };
                for op in &ops {
                    run_op(&ctx, op, &mut tiles)?;
                }
                tiles
            }
        };
        Ok(LevelResult { job: self, tiles, elapsed_us: started.elapsed().as_micros() as u64 })
    }
}

impl TriDexelWorkpiece {
    /// Prepares the change of `cell` to `level` (clamped to the supported levels). `None` when the cell is
    /// already there; `RES_LOG_TRUNCATED` when a refinement needs dropped ops.
    pub fn prepare_level_change(&self, cell: CellId, level: i8) -> Result<Option<LevelJob>, WorkpieceError> {
        let to = level.clamp(FINEST_LEVEL, COARSEST_LEVEL);
        let from = self.levels.level(cell);
        if to == from {
            return Ok(None);
        }
        let n0 = (self.ops.len() as u64).saturating_sub(1);
        let work = if to > from {
            Work::Ready(self.coarsened(cell, from, to))
        } else {
            let start = self.ops.last_reset_at_or_before(n0);
            if self.ops.truncated_before().is_some_and(|t| start < t) {
                return Err(WorkpieceError::LogTruncated(format!(
                    "cell {},{},{} needs ops dropped from the op log",
                    cell.x, cell.y, cell.z
                )));
            }
            let Some(EditOp::Reset { shape }) = self.ops.op(start).as_deref().cloned() else {
                return Err(WorkpieceError::LogTruncated(format!("reset op {start} is not available")));
            };
            let mut ops = Vec::new();
            for index in self.index.ops(cell, Some(start), n0) {
                let op = self
                    .ops
                    .op(index)
                    .ok_or_else(|| WorkpieceError::LogTruncated(format!("op {index} was dropped")))?;
                ops.push(op);
            }
            Work::Replay {
                dims: self.dims,
                shape: Box::new(shape),
                ops,
                max_len: usize::from(self.cfg.max_intervals_per_ray),
                version: self.version,
            }
        };
        Ok(Some(LevelJob { cell, from, to, n0, level_epoch: self.level_epoch, work }))
    }

    /// Swaps a finished level change in: applies the ops logged since the job was prepared, replaces the cell's
    /// tiles and journals `TileLevelChanged`. `RES_REFINE_STALE` when a reset, an import or another level change
    /// happened meanwhile (the result is dropped; the planner asks again). Returns the new version.
    pub fn finish_level_change(&mut self, result: LevelResult, time: SimTime) -> Result<u64, WorkpieceError> {
        let LevelResult { job, mut tiles, .. } = result;
        let cell = job.cell;
        if job.level_epoch != self.level_epoch || self.levels.level(cell) != job.from {
            return Err(WorkpieceError::RefineStale(format!(
                "cell {},{},{} changed while its level change ran",
                cell.x, cell.y, cell.z
            )));
        }
        let last = (self.ops.len() as u64).saturating_sub(1);
        if last > job.n0 {
            let levels = CellLevels::uniform(job.to);
            let ctx = PassCtx {
                dims: &self.dims,
                levels: &levels,
                only_cell: Some(cell),
                max_len: usize::from(self.cfg.max_intervals_per_ray),
                pool: None,
                version: self.version,
            };
            for index in self.index.ops(cell, Some(job.n0), last) {
                let op = self
                    .ops
                    .op(index)
                    .ok_or_else(|| WorkpieceError::LogTruncated(format!("op {index} was dropped")))?;
                run_op(&ctx, &op, &mut tiles)?;
            }
        }
        let old = tiles_of_cell(&self.dims, cell, job.from);
        let mut changed: Vec<TileId> = old.clone();
        for id in &old {
            self.tiles.remove(id);
        }
        self.levels.set(cell, job.to);
        changed.extend(tiles.keys().copied());
        changed.sort_unstable();
        changed.dedup();
        let kind = ChangeKind::TileLevelChanged {
            cell_x: cell.x,
            cell_y: cell.y,
            cell_z: cell.z,
            from: job.from,
            to: job.to,
        };
        let version = self.journal_edit(kind, changed, time, ChangeSource::Planner);
        for (id, mut tile) in tiles {
            if tile.is_default_empty() {
                continue;
            }
            let t = Arc::make_mut(&mut tile);
            t.version = version;
            t.applied_op_index = last;
            self.tiles.insert(id, tile);
        }
        Ok(version)
    }

    /// Changes the level of `cell` now, on this thread (tests, forcing, small workpieces). Returns the new
    /// version, or `None` when the cell already was at that level.
    pub fn set_cell_level_now(
        &mut self,
        cell: CellId,
        level: i8,
        time: SimTime,
    ) -> Result<Option<u64>, WorkpieceError> {
        let Some(job) = self.prepare_level_change(cell, level)? else { return Ok(None) };
        let result = job.run()?;
        self.finish_level_change(result, time).map(Some)
    }

    /// Every tile rebuilt from the op log with every cell at `levels` (export at a level, Full rebuild), without
    /// touching the live workpiece.
    pub fn replay_at(&self, levels: &CellLevels) -> Result<BTreeMap<TileId, Arc<Tile>>, WorkpieceError> {
        let n = (self.ops.len() as u64).saturating_sub(1);
        let start = self.ops.last_reset_at_or_before(n);
        if self.ops.truncated_before().is_some_and(|t| start < t) {
            return Err(WorkpieceError::LogTruncated("the op log no longer reaches the last reset".into()));
        }
        let Some(EditOp::Reset { shape }) = self.ops.op(start).as_deref().cloned() else {
            return Err(WorkpieceError::LogTruncated(format!("reset op {start} is not available")));
        };
        let mut tiles = self.build_at(levels, &shape);
        let ctx = PassCtx {
            dims: &self.dims,
            levels,
            only_cell: None,
            max_len: usize::from(self.cfg.max_intervals_per_ray),
            pool: self.pool.as_deref(),
            version: self.version,
        };
        for index in start + 1..=n {
            let op = self
                .ops
                .op(index)
                .ok_or_else(|| WorkpieceError::LogTruncated(format!("op {index} was dropped")))?;
            run_op(&ctx, &op, &mut tiles)?;
        }
        Ok(tiles)
    }

    /// Sets every cell to `level` by rebuilding from the op log (Full mode switch, `Resample`); journals
    /// `Rebuild`. A no-op when every cell already is at `level`.
    pub fn force_uniform_level(&mut self, level: i8, time: SimTime) -> Result<(), WorkpieceError> {
        if self.levels.is_uniform() && self.levels.default_level() == level {
            return Ok(());
        }
        let levels = CellLevels::uniform(level.clamp(FINEST_LEVEL, COARSEST_LEVEL));
        let tiles = self.replay_at(&levels)?;
        let mut changed: Vec<TileId> = self.tiles.keys().chain(tiles.keys()).copied().collect();
        changed.sort_unstable();
        changed.dedup();
        self.tiles = tiles;
        self.levels = levels;
        self.level_epoch += 1;
        let version = self.journal_edit(ChangeKind::Rebuild, changed, time, ChangeSource::Planner);
        for tile in self.tiles.values_mut() {
            Arc::make_mut(tile).version = version;
        }
        Ok(())
    }

    /// The coarser tiles of `cell` at `to`, copied from its tiles at `from` (`to > from`).
    fn coarsened(&self, cell: CellId, from: i8, to: i8) -> BTreeMap<TileId, Arc<Tile>> {
        let d = u32::try_from(i32::from(to) - i32::from(from)).unwrap_or(0);
        let mut out = BTreeMap::new();
        for id in tiles_of_cell(&self.dims, cell, to) {
            let mut tile = super::fresh_tile(&self.dims, id, None, self.version);
            tile.ensure_dense();
            let edge = usize::from(tile.edge());
            let TileState::Dense(dense) = &mut tile.state else { continue };
            for index in 0..edge * edge {
                if !dense.heads[index].present() {
                    continue;
                }
                let (a, b) = LatticeDims::ray_of_tile(&id, index);
                let (src, at) = self.dims.tile_of_ray(id.axis, from, a << d, b << d, id.w);
                // Borrowed, no per-ray allocation.
                let single;
                let ray: &[crate::types::Interval] = match self.tiles.get(&src).map(|t| &t.state) {
                    Some(TileState::Dense(old)) => old.ray(at),
                    Some(TileState::Uniform(Some(iv))) => {
                        single = [*iv];
                        &single
                    }
                    Some(TileState::Uniform(None)) | None => &[],
                };
                if !ray.is_empty() {
                    let _ = dense.write_ray(index, ray, usize::MAX);
                }
            }
            finish_tile(&mut tile);
            if !tile.is_default_empty() {
                out.insert(id, Arc::new(tile));
            }
        }
        debug_assert!(out.keys().all(|id| cell_of_tile(id) == cell));
        out
    }
}

/// Collapses, compacts and refreshes the hull of a tile built ray by ray.
pub(super) fn finish_tile(tile: &mut Tile) {
    tile.try_collapse();
    if let TileState::Dense(dense) = &mut tile.state {
        if dense.live == 0 {
            tile.state = TileState::Uniform(None);
        } else {
            dense.compact();
        }
    }
    tile.refresh_hull();
}
