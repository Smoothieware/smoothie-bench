//! The editable tri-dexel workpiece (spec 04 4.3, plan 04 WP-11 and WP-15 to WP-19), with per-cell levels
//! (spec 12, plan 12 AR-02 to AR-09). Simulator only (feature `engine`). In Full mode every cell is at level 0;
//! in Optimized mode cells start at the background level and the resolution manager refines and coarsens them.
mod analytic_line;
mod apply;
mod ball_history;
mod ball_path;
mod ball_sweep;
mod cells;
mod checkpoint;
mod confirm_cache;
mod exact_query;
mod flood;
pub mod inspection;
pub mod inspection_mesh;
mod layers;
pub mod levels;
mod oracle;
pub mod precision;
mod refixture;
mod sphere_contact;
mod stock;
mod translated_probe;
pub(crate) use oracle::ray_cell;
pub use refixture::ResampleReport;
pub use sphere_contact::SphereContact;
use stock::check_shape;
pub use translated_probe::{ProbeContact, ProbeShape, ProbeTarget, TranslatedProbe};
mod pass;
pub mod ray_edit;
pub(crate) mod resample_tiles;
mod screening;
pub use screening::{ScreeningCounters, SCREENING};

use crate::error::WorkpieceError;
use crate::journal::{ChangeJournal, ChangeKind, ChangeSource, WorkpieceChange};
use crate::lattice::LatticeDims;
use crate::materials::TagTable;
use crate::ops::{EditOp, InitialShape, ResolutionMode, WorkpieceConfig};
use crate::resolution::geometry::{cell_of_tile, CellLevels, COARSEST_LEVEL, FINEST_LEVEL};
use crate::resolution::op_log::{OpLog, OpLogConfig};
use crate::resolution::tile_index::CellIndex;
pub use crate::tile::fresh_tile;
use crate::tile::{DenseTile, Tile, TileState, TileView};
use crate::types::{Aabb, Axis, CellId, IntervalBuf, TileId};
use bench_types::SimTime;
use ray_edit::{initial_ray, LayerRay};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Counters of a workpiece.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkpieceStats {
    /// Stored tiles.
    pub tiles: u64,
    /// Of which uniform.
    pub uniform_tiles: u64,
    /// Of which dense.
    pub dense_tiles: u64,
    /// Live intervals.
    pub intervals: u64,
    /// Approximate bytes held by tiles.
    pub memory_bytes: u64,
    /// Ops in the op log.
    pub ops: u64,
    /// Current version.
    pub version: u64,
    /// Current epoch.
    pub epoch: u32,
}

/// The editable workpiece.
pub struct TriDexelWorkpiece {
    cfg: WorkpieceConfig,
    dims: LatticeDims,
    tiles: BTreeMap<TileId, Arc<Tile>>,
    precision: Option<precision::PrecisionTiles>,
    /// Op log; index 0 is the initial shape as a `Reset`.
    ops: OpLog,
    /// False for snapshots imported without their edit history.
    pub(crate) has_oracle_history: bool,
    /// Newest op of an imported saved part's own log: the part as it arrived is its starting stock.
    pub(crate) imported_at_op: Option<u64>,
    /// Ops per cell since the last `Reset`.
    index: CellIndex,
    /// Level of every cell.
    levels: CellLevels,
    /// Materials the logged ops have put in since the last `Reset`.
    materials: std::collections::BTreeSet<u8>,
    /// Bumped by every `Reset` and import; a refinement prepared before is stale.
    level_epoch: u64,
    version: u64,
    journal: ChangeJournal,
    tags: TagTable,
    pool: Option<Arc<rayon::ThreadPool>>,
    notes: Vec<String>,
    /// Level-0 rays of coarse cells kept for safety confirmations (`confirm_cache.rs`).
    confirm: Mutex<confirm_cache::ConfirmCache>,
    /// Dose and plotter layers (`layers.rs`).
    layers: crate::layers::Layers,
}

impl std::fmt::Debug for TriDexelWorkpiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TriDexelWorkpiece")
            .field("id", &self.cfg.id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl TriDexelWorkpiece {
    /// Creates a workpiece in epoch `epoch` (`WP_PITCH_OUT_OF_RANGE`, `WP_BOUNDS_TOO_LARGE`, `WP_LATTICE_TOO_BIG`,
    /// `WP_MATERIAL_UNKNOWN`, `WP_HEIGHTMAP_UNIMPLEMENTED`).
    pub fn create(cfg: WorkpieceConfig, epoch: u32) -> Result<Self, WorkpieceError> {
        if let InitialShape::FromWorkpieceFile { path } = &cfg.initial {
            let mut imported = crate::export::decode_sbwp(&std::fs::read(path)?, epoch)?;
            imported.cfg.id = cfg.id;
            return Ok(imported);
        }
        let dims = LatticeDims::new(cfg.bounds_min, cfg.bounds_max, cfg.full_pitch_mm)?;
        let notes = Vec::new();
        check_shape(&cfg, &cfg.initial)?;
        let default_level = initial_level(&cfg);
        let journal = ChangeJournal::new(epoch, cfg.journal_retention_versions);
        let shape = cfg.initial.clone();
        let layers = Self::new_layers(&dims);
        let mut wp = Self {
            cfg,
            dims,
            tiles: BTreeMap::new(),
            precision: None,
            ops: OpLog::new(&cfg_name(epoch), OpLogConfig::default()),
            has_oracle_history: true,
            imported_at_op: None,
            index: CellIndex::new(),
            levels: CellLevels::uniform(default_level),
            materials: std::collections::BTreeSet::new(),
            level_epoch: 0,
            version: 0,
            journal,
            tags: TagTable::default(),
            pool: None,
            notes,
            confirm: Mutex::default(),
            layers,
        };
        wp.log_op(Arc::new(EditOp::Reset { shape: shape.clone() }), None, None, SimTime::ZERO);
        wp.tiles = wp.build(&shape);
        Ok(wp)
    }

    /// Appends an op to the log and lists it in the cell index (a `Reset` clears the index); returns its index.
    fn log_op(
        &mut self,
        op: Arc<EditOp>,
        cells: Option<&[CellId]>,
        bbox: Option<Aabb>,
        time: SimTime,
    ) -> u64 {
        let reset = matches!(*op, EditOp::Reset { .. });
        let additive = matches!(*op, EditOp::Add { .. } | EditOp::AddBox { .. });
        let index = self.ops.len() as u64;
        if reset {
            self.materials.clear();
        }
        self.materials.extend(op_material(&op));
        self.confirm_cache().note_op(index, reset, additive, bbox);
        if let Err(e) = self.ops.append(op, bbox, time.0) {
            self.notes.push(format!("op log spill failed: {e}"));
        }
        if reset {
            self.index.clear();
            self.level_epoch += 1;
        } else {
            self.index.add(index, cells);
        }
        index
    }

    /// The only material the part can hold, or `None` when it is empty or may hold several. Costs no ray query.
    #[must_use]
    pub fn sole_material(&self) -> Option<u8> {
        self.materials.first().copied().filter(|_| self.materials.len() == 1)
    }

    /// The confirmation cache (a poisoned lock only means a panicking reader; the cache is rebuilt from the log).
    fn confirm_cache(&self) -> MutexGuard<'_, confirm_cache::ConfirmCache> {
        self.confirm.lock().unwrap_or_else(|poisoned| {
            let mut guard = poisoned.into_inner();
            *guard = confirm_cache::ConfirmCache::default();
            guard
        })
    }

    /// Bytes held by the level-0 confirmation cache of coarse cells (counted in the resolution budget).
    #[must_use]
    pub fn confirm_cache_bytes(&self) -> u64 {
        self.confirm_cache().bytes() as u64
    }

    /// Sets the op log limits (spill directory and caps; spec 12 12.4).
    pub fn set_op_log_config(&mut self, cfg: OpLogConfig) {
        self.ops.set_config(cfg);
    }

    /// Level of every cell.
    #[must_use]
    pub fn cell_levels(&self) -> &CellLevels {
        &self.levels
    }

    /// Level of the cell `cell`.
    #[must_use]
    pub fn level_of(&self, cell: CellId) -> i8 {
        self.levels.level(cell)
    }

    /// Changes the resolution mode. Full forces every cell to level 0 (rebuilt from the log); Optimized only
    /// changes the default for future resets (the resolution manager coarsens cells as interest moves away).
    pub fn set_mode(&mut self, mode: ResolutionMode, time: SimTime) -> Result<(), WorkpieceError> {
        self.cfg.resolution_mode = mode;
        if mode == ResolutionMode::Full {
            self.force_uniform_level(FINEST_LEVEL, time)?;
        }
        Ok(())
    }

    /// Replaces the content by imported tiles and op log (`.sbwp` import). The import is the new base: the
    /// oracle replays from the last `Reset` of the imported log.
    pub fn install(&mut self, tiles: Vec<Tile>, ops: Vec<EditOp>, initial: crate::ops::InitialShape) {
        self.install_timed(tiles, ops.into_iter().map(|op| (op, SimTime::ZERO)).collect(), initial);
    }

    pub(crate) fn install_timed(
        &mut self,
        mut tiles: Vec<Tile>,
        ops: Vec<(EditOp, SimTime)>,
        initial: crate::ops::InitialShape,
    ) {
        self.precision = None;
        self.cfg.initial = initial;
        self.has_oracle_history = !ops.is_empty();
        if self.has_oracle_history {
            let last = (ops.len() - 1) as u64;
            for tile in &mut tiles {
                tile.applied_op_index = last;
            }
        }
        self.levels = CellLevels::from_exceptions(
            self.levels.default_level(),
            tiles.iter().map(|tile| (cell_of_tile(&tile.id), tile.id.level)),
        );
        self.tiles =
            tiles.into_iter().filter(|t| !t.is_default_empty()).map(|t| (t.id, Arc::new(t))).collect();
        if !ops.is_empty() {
            *self.confirm_cache() = confirm_cache::ConfirmCache::default();
            self.ops = OpLog::new(&cfg_name(self.journal.epoch()), OpLogConfig::default());
            self.index.clear();
            for (op, time) in ops {
                let (cells, bbox) = pass::op_reach(&self.dims, &op);
                self.log_op(Arc::new(op), cells.as_deref(), bbox, time);
            }
        }
        self.level_epoch += 1;
    }

    pub(crate) fn install_levels(&mut self, levels: CellLevels) {
        self.levels = levels;
    }

    /// Runs tile passes on `threads` workers (1 = serial; results are identical for every count).
    pub fn set_threads(&mut self, threads: usize) -> Result<(), WorkpieceError> {
        self.pool = if threads <= 1 {
            None
        } else {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .thread_name(|i| format!("edit-{i}"))
                .build()
                .map_err(|e| WorkpieceError::Io(e.to_string()))?;
            Some(Arc::new(pool))
        };
        Ok(())
    }

    /// Configuration (with the resolution mode actually used).
    #[must_use]
    pub fn config(&self) -> &WorkpieceConfig {
        &self.cfg
    }

    /// Lattice dimensions.
    #[must_use]
    pub fn dims(&self) -> &LatticeDims {
        &self.dims
    }

    /// Notes about decisions taken at creation (for example the resolution-mode fallback).
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Current version.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The change journal.
    #[must_use]
    pub fn journal(&self) -> &ChangeJournal {
        &self.journal
    }

    /// The op log (index 0 is the initial shape).
    #[must_use]
    pub fn op_log(&self) -> &OpLog {
        &self.ops
    }

    /// Whether the workpiece's base geometry can be reconstructed from its saved edit log.
    #[must_use]
    pub fn has_oracle_history(&self) -> bool {
        self.has_oracle_history
    }

    /// Marks the content as an imported part: inspection compares later edits with it as it is now, not with
    /// the start of the history it brought along. A later `Reset` starts a new starting stock as usual.
    pub fn mark_imported(&mut self) {
        self.imported_at_op = (self.ops.len() as u64).checked_sub(1);
    }

    /// The per-cell op index.
    #[must_use]
    pub fn cell_index(&self) -> &CellIndex {
        &self.index
    }

    /// Tags.
    #[must_use]
    pub fn tags(&self) -> &TagTable {
        &self.tags
    }

    /// Mutable tags (processes allocate theirs).
    pub fn tags_mut(&mut self) -> &mut TagTable {
        &mut self.tags
    }

    /// A copy-on-write handle of a tile (`None` when the tile holds no material and is not stored).
    #[must_use]
    pub fn tile_handle(&self, id: TileId) -> Option<Arc<Tile>> {
        self.tiles.get(&id).cloned()
    }

    /// Every stored tile, sorted.
    pub fn tiles(&self) -> impl Iterator<Item = (&TileId, &Arc<Tile>)> {
        self.tiles.iter()
    }

    /// The tile view of a tile id: the stored tile, or `None` when it is empty.
    #[must_use]
    pub fn tile(&self, id: &TileId) -> Option<&Tile> {
        self.tiles.get(id).map(AsRef::as_ref)
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> WorkpieceStats {
        let mut stats = WorkpieceStats {
            ops: self.ops.len() as u64,
            version: self.version,
            epoch: self.journal.epoch(),
            ..WorkpieceStats::default()
        };
        for tile in self.tiles.values() {
            stats.tiles += 1;
            match tile.state {
                TileState::Uniform(_) => stats.uniform_tiles += 1,
                TileState::Dense(_) => stats.dense_tiles += 1,
            }
            stats.intervals += tile.live_intervals();
            stats.memory_bytes += tile.byte_size() as u64;
        }
        stats
    }

    /// Deterministic hash of the content of every tile (ids and intervals; versions excluded), xxh3-64.
    #[must_use]
    pub fn checksum(&self) -> u64 {
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        for (id, tile) in &self.tiles {
            hasher.update(&[id.axis.wire(), id.level as u8]);
            for n in [id.u, id.v, id.w] {
                hasher.update(&n.to_le_bytes());
            }
            match &tile.state {
                TileState::Uniform(content) => {
                    hasher.update(&[0xFF]);
                    if let Some(iv) = content {
                        hasher.update(&iv.to_bytes());
                    }
                }
                TileState::Dense(dense) => {
                    for index in 0..dense.heads.len() {
                        let ray = dense.ray(index);
                        let present = u8::from(dense.heads[index].present());
                        hasher.update(&[present, ray.len() as u8, (ray.len() >> 8) as u8]);
                        for iv in ray {
                            hasher.update(&iv.to_bytes());
                        }
                    }
                }
            }
        }
        hasher.digest()
    }

    /// Records a journal entry for an edit that changed `tiles` and returns the new version.
    fn journal_edit(
        &mut self,
        kind: ChangeKind,
        mut tiles: Vec<TileId>,
        time: SimTime,
        source: ChangeSource,
    ) -> u64 {
        if let Some(window) = self.precision.take() {
            window.extend_changed_tiles(&mut tiles);
        }
        self.journal_change(kind, tiles, time, source)
    }

    fn journal_change(
        &mut self,
        kind: ChangeKind,
        tiles: Vec<TileId>,
        time: SimTime,
        source: ChangeSource,
    ) -> u64 {
        self.version += 1;
        self.journal.push(WorkpieceChange { version: self.version, sim_time: time, kind, source, tiles });
        self.version
    }

    /// Builds every tile of `shape` at the current cell levels.
    fn build(&self, shape: &InitialShape) -> BTreeMap<TileId, Arc<Tile>> {
        self.build_at(&self.levels, shape)
    }

    /// Builds every tile of `shape` at `levels`.
    fn build_at(&self, levels: &CellLevels, shape: &InitialShape) -> BTreeMap<TileId, Arc<Tile>> {
        if matches!(shape, InitialShape::Empty) {
            return BTreeMap::new();
        }
        let ids = tile_ids_of(&self.dims, levels);
        let dims = self.dims;
        let version = self.version;
        let make = |id: &TileId| build_tile(&dims, shape, *id, version).map(|t| (*id, Arc::new(t)));
        let built: Vec<(TileId, Arc<Tile>)> = match &self.pool {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| ids.par_iter().filter_map(make).collect())
            }
            None => ids.iter().filter_map(make).collect(),
        };
        built.into_iter().collect()
    }
}

/// Every tile id of `levels`, sorted.
fn tile_ids_of(dims: &LatticeDims, levels: &CellLevels) -> Vec<TileId> {
    let mut ids = Vec::new();
    for level in levels.levels_in_use() {
        for axis in Axis::ALL {
            let all = dims.all_tiles(axis, level);
            if levels.is_uniform() {
                ids.extend(all);
            } else {
                ids.extend(all.into_iter().filter(|id| levels.level(cell_of_tile(id)) == level));
            }
        }
    }
    ids.sort_unstable();
    ids
}

/// Default cell level of a new workpiece: 0 in Full mode, the background level (clamped to the supported
/// levels and to `k_max`) in Optimized mode.
fn initial_level(cfg: &WorkpieceConfig) -> i8 {
    match cfg.resolution_mode {
        ResolutionMode::Full => FINEST_LEVEL,
        ResolutionMode::Optimized => {
            cfg.background_level.clamp(FINEST_LEVEL, cfg.k_max.clamp(FINEST_LEVEL, COARSEST_LEVEL))
        }
    }
}

/// Spill file name stem of a workpiece's op log.
fn cfg_name(epoch: u32) -> String {
    format!("{}-{epoch}-{}", std::process::id(), NEXT_LOG.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

static NEXT_LOG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The material an op puts into the part, if it adds any.
fn op_material(op: &EditOp) -> Option<u8> {
    use crate::ops::InitialShape as Shape;
    let material = match op {
        EditOp::Add { params, .. } => params.material,
        EditOp::AddBox { material, .. }
        | EditOp::Reset {
            shape:
                Shape::Block { material }
                | Shape::Cylinder { material, .. }
                | Shape::Mesh { material, .. }
                | Shape::PlacedMesh { material, .. }
                | Shape::OrientedBody { material, .. }
                | Shape::BlockWithOffset { material, .. },
        } => *material,
        _ => return None,
    };
    Some(material.0)
}

/// Builds one tile of an initial shape; `None` when it holds no material.
pub(crate) fn build_tile(dims: &LatticeDims, shape: &InitialShape, id: TileId, version: u64) -> Option<Tile> {
    if let Some(fast) = block_tile(dims, shape, id, version) {
        return fast;
    }
    let mut tile = fresh_tile(dims, id, None, version);
    let edge = usize::from(tile.edge());
    let mut buf = IntervalBuf::new();
    let mut dense = match std::mem::replace(&mut tile.state, TileState::Uniform(None)) {
        TileState::Dense(dense) => dense,
        TileState::Uniform(_) => DenseTile::filled(edge as u16, &[], &|_| true),
    };
    for index in 0..edge * edge {
        if !dense.heads[index].present() {
            continue;
        }
        let (a, b) = LatticeDims::ray_of_tile(&id, index);
        initial_ray(dims, shape, &LayerRay::new(dims, id.axis, id.level, a, b, id.w), &mut buf);
        if !buf.is_empty() {
            // Initial shapes have at most a few intervals per ray; the cap cannot be reached.
            let _ = dense.write_ray(index, &buf, usize::MAX);
        }
    }
    if dense.live == 0 {
        return None;
    }
    tile.state = TileState::Dense(dense);
    tile.try_collapse();
    if let TileState::Dense(dense) = &mut tile.state {
        dense.compact();
    }
    tile.refresh_hull();
    Some(tile)
}

/// Fast path for block stock: a tile whose rays all exist and whose corner rays both lie laterally inside the
/// block's half-open footprint holds the same single interval in every ray (the footprint is a rectangle, so
/// every ray between the corners is inside too). `None` when the fast path does not apply.
#[allow(clippy::option_option)]
fn block_tile(dims: &LatticeDims, shape: &InitialShape, id: TileId, version: u64) -> Option<Option<Tile>> {
    let (min, max) = match shape {
        InitialShape::Block { .. } => (dims.origin, dims.origin + dims.extent),
        InitialShape::BlockWithOffset { min, max, .. } => (*min, *max),
        _ => return None,
    };
    let e = u32::from(crate::types::tile_edge(id.level));
    let (na, nb) = dims.ray_counts(id.axis, id.level);
    let (a0, b0) = (id.u as u32 * e, id.v as u32 * e);
    let (a1, b1) = (a0 + e - 1, b0 + e - 1);
    if a1 >= na || b1 >= nb {
        return None;
    }
    let first = LayerRay::new(dims, id.axis, id.level, a0, b0, id.w);
    let last = LayerRay::new(dims, id.axis, id.level, a1, b1, id.w);
    if !(first.laterally_inside(min, max) && last.laterally_inside(min, max)) {
        return None;
    }
    let mut buf = IntervalBuf::new();
    initial_ray(dims, shape, &first, &mut buf);
    Some(buf.first().copied().map(|iv| fresh_tile(dims, id, Some(iv), version)))
}

/// Every tile view of a workpiece over a closure (used by surfaces and exports).
pub fn for_each_tile(wp: &TriDexelWorkpiece, mut f: impl FnMut(&dyn TileView)) {
    for tile in wp.tiles.values() {
        f(tile.as_ref());
    }
}
