//! Tile passes of one op over any tile map (plan 04 WP-15 to WP-19, made level aware by plan 12 AR-02): the
//! tiles an op touches are taken out of the map, each runs its items in path order (in parallel across tiles
//! on the `edit-*` pool), then they are put back in key order. Integer volume sums and maxima make the result
//! identical for every thread count.
//!
//! Every cell is edited at its own level: for each level in use, the items are clipped to that level's rays and
//! only tiles of cells at that level are visited. The same code applies ops to the live workpiece, replays a
//! cell for refinement and applies the delta ops of a finished refinement, so all three agree ray for ray.
use super::fresh_tile;
use super::ray_edit::{box_ray, edit_from_ranges, same, stamp_ray_from, sweep_action, LayerRay, StampAction};
use crate::error::WorkpieceError;
use crate::lattice::{LatticeDims, RayRect};
use crate::ops::{EditOp, StampSweep};
use crate::resolution::geometry::{cell_of_tile, cells_in_range, cells_meeting, CellLevels};
use crate::resolution::tile_index::GLOBAL_THRESHOLD;
use crate::stamp::{PreparedBody, Ranges};
use crate::sweep::{plan_substeps, sweep_items};
use crate::tile::{Tile, TileState};
use crate::types::{tile_edge, Aabb, Axis, CellId, Interval, IntervalBuf, TileId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Where one item (a stamp of a sweep, or a box) reaches in one set at one level.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ItemGeom {
    rect: RayRect,
    /// Range along the ray axis, mm from the lattice origin.
    along: (f64, f64),
}

/// What one item does to one ray.
enum ItemEdit<'a> {
    Stamps { prepared: &'a [PreparedBody], action: StampAction },
    Boxes { boxes: &'a [Aabb], add: Option<(u8, u8)> },
}

/// Result of the passes of one op.
#[derive(Default, Debug)]
pub(crate) struct PassResult {
    pub changed: Vec<TileId>,
    pub removed_um3: i64,
    pub added_um3: i64,
    pub depth: f64,
    pub rays_touched: u64,
    pub partial: bool,
    pub clipped: bool,
    /// Cells the op can reach (`None`: more than the global threshold).
    pub cells: Option<Vec<CellId>>,
    /// Union of the item boxes.
    pub bbox: Option<Aabb>,
    pub level_range: Option<(i8, i8)>,
}

/// Fewest (tile, item) pairs for which a pass uses the worker pool.
const MIN_POOLED_TILE_ITEMS: usize = 48;

/// Per-tile outcome of a pass.
struct TileOutcome {
    changed: bool,
    removed_um3: i64,
    added_um3: i64,
    depth: f64,
    rays_touched: u64,
    partial: bool,
}

/// Everything a pass needs besides the tiles.
pub(crate) struct PassCtx<'a> {
    pub dims: &'a LatticeDims,
    pub levels: &'a CellLevels,
    /// Only tiles of this cell (refinement replay and delta ops).
    pub only_cell: Option<CellId>,
    pub max_len: usize,
    pub pool: Option<&'a rayon::ThreadPool>,
    /// Version given to tiles created by additions.
    pub version: u64,
}

fn clipped(dims: &LatticeDims, bbox: &Aabb) -> bool {
    let lo = dims.origin;
    let hi = dims.origin + dims.extent;
    bbox.min.cmplt(lo).any() || bbox.max.cmpgt(hi).any()
}

fn geom(dims: &LatticeDims, axis: Axis, level: i8, bbox: &Aabb) -> Option<ItemGeom> {
    let (pa, pb) = axis.plane_axes();
    let rect = dims.rays_in_rect(
        axis,
        level,
        (pa.coord(bbox.min), pb.coord(bbox.min)),
        (pa.coord(bbox.max), pb.coord(bbox.max)),
    )?;
    let origin = dims.origin_along(axis);
    let along = (axis.coord(bbox.min) - origin, axis.coord(bbox.max) - origin);
    // Tiles hold material up to the top of their last cell layer, which can be above the stock (a deposit on top
    // of it), so the item is tested against the layers, not the stock extent.
    let top = dims.layer_bounds(dims.layers(axis) - 1).1;
    (along.1 >= 0.0 && along.0 <= top).then_some(ItemGeom { rect, along })
}

/// Cells reached by `boxes` (`None` once more than the global threshold).
fn reach(dims: &LatticeDims, boxes: &[Aabb]) -> Option<Vec<CellId>> {
    let mut cells = BTreeSet::new();
    for bbox in boxes {
        let Some((lo, hi)) = cells_meeting(dims, bbox) else { continue };
        if crate::resolution::geometry::range_len(lo, hi) > GLOBAL_THRESHOLD {
            return None;
        }
        cells.extend(cells_in_range(lo, hi));
        if cells.len() as u64 > GLOBAL_THRESHOLD {
            return None;
        }
    }
    Some(cells.into_iter().collect())
}

/// The item boxes of an op (`None`: the op reaches everything or nothing addressable, such as a `Reset`).
pub(crate) fn op_boxes(dims: &LatticeDims, op: &EditOp) -> Option<Vec<Aabb>> {
    match op {
        EditOp::SubtractBox { min, max } | EditOp::AddBox { min, max, .. } => {
            Some(vec![Aabb { min: *min, max: *max }])
        }
        EditOp::SubtractBoxes { boxes } => Some(boxes.clone()),
        EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
            let cutting_only = matches!(op, EditOp::Subtract { .. });
            let path = &sweep.path;
            let plan = plan_substeps(
                &path.start,
                &path.end,
                path.max_substep_mm,
                dims.pitch,
                sweep.body.bounding_radius(),
            )
            .ok()?;
            Some(
                sweep_items(&sweep.body, &path.start, &path.end, &plan, cutting_only)
                    .into_iter()
                    .map(|(_, b)| b)
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Cells and box an op can reach, for the cell index (import and rebuild).
pub(crate) fn op_reach(dims: &LatticeDims, op: &EditOp) -> (Option<Vec<CellId>>, Option<Aabb>) {
    match op_boxes(dims, op) {
        Some(boxes) => (reach(dims, &boxes), boxes.iter().copied().reduce(Aabb::union)),
        None => (None, None),
    }
}

/// Applies `op` (not a `Reset`; refixture, layer and flood ops are refused before) to `tiles`.
pub(crate) fn run_op(
    ctx: &PassCtx<'_>,
    op: &EditOp,
    tiles: &mut BTreeMap<TileId, Arc<Tile>>,
) -> Result<PassResult, WorkpieceError> {
    let mut result = PassResult::default();
    match op {
        EditOp::SubtractBox { min, max } => {
            box_passes(ctx, &[Aabb { min: *min, max: *max }], None, tiles, &mut result);
        }
        EditOp::SubtractBoxes { boxes } => box_passes(ctx, boxes, None, tiles, &mut result),
        EditOp::AddBox { min, max, material, tag } => {
            box_passes(ctx, &[Aabb { min: *min, max: *max }], Some((material.0, tag.0)), tiles, &mut result);
        }
        EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
            let action = sweep_action(op).unwrap_or(StampAction::Subtract);
            sweep_passes(ctx, sweep, action, tiles, &mut result)?;
        }
        EditOp::Reset { .. }
        | EditOp::Refixture { .. }
        | EditOp::LayerOp { .. }
        | EditOp::DeleteConnectedBody { .. } => {}
    }
    result.changed.sort_unstable();
    Ok(result)
}

fn box_passes(
    ctx: &PassCtx<'_>,
    boxes: &[Aabb],
    add: Option<(u8, u8)>,
    tiles: &mut BTreeMap<TileId, Arc<Tile>>,
    result: &mut PassResult,
) {
    result.clipped = boxes.iter().any(|bbox| clipped(ctx.dims, bbox));
    result.cells = reach(ctx.dims, boxes);
    result.bbox = boxes.iter().copied().reduce(Aabb::union);
    let edit = ItemEdit::Boxes { boxes, add };
    for axis in Axis::ALL {
        pass_set(ctx, axis, boxes, &edit, add.is_some(), tiles, result);
    }
}

fn sweep_passes(
    ctx: &PassCtx<'_>,
    sweep: &StampSweep,
    action: StampAction,
    tiles: &mut BTreeMap<TileId, Arc<Tile>>,
    result: &mut PassResult,
) -> Result<(), WorkpieceError> {
    let cutting_only = matches!(action, StampAction::Subtract);
    let tool_length = sweep.body.bounding_radius();
    let path = &sweep.path;
    let plan = plan_substeps(&path.start, &path.end, path.max_substep_mm, ctx.dims.pitch, tool_length)?;
    let (prepared, boxes): (Vec<PreparedBody>, Vec<Aabb>) =
        sweep_items(&sweep.body, &path.start, &path.end, &plan, cutting_only).into_iter().unzip();
    result.clipped = boxes.iter().any(|b| clipped(ctx.dims, b));
    result.cells = reach(ctx.dims, &boxes);
    result.bbox = boxes.iter().copied().reduce(Aabb::union);
    let edit = ItemEdit::Stamps { prepared: &prepared, action };
    for axis in Axis::ALL {
        pass_set(ctx, axis, &boxes, &edit, !cutting_only, tiles, result);
    }
    Ok(())
}

/// One set: every level in use (or the filtered cell's level).
fn pass_set(
    ctx: &PassCtx<'_>,
    axis: Axis,
    boxes: &[Aabb],
    edit: &ItemEdit<'_>,
    adds: bool,
    tiles: &mut BTreeMap<TileId, Arc<Tile>>,
    result: &mut PassResult,
) {
    let levels: Vec<i8> = match ctx.only_cell {
        Some(cell) => vec![ctx.levels.level(cell)],
        None => ctx.levels.levels_in_use().collect(),
    };
    for level in levels {
        let geoms: Vec<Option<ItemGeom>> = boxes.iter().map(|b| geom(ctx.dims, axis, level, b)).collect();
        if geoms.iter().all(Option::is_none) {
            continue;
        }
        pass_items(ctx, axis, level, &geoms, edit, adds, tiles, result);
    }
}

/// One set at one level: assigns items to tiles, runs the tiles (in parallel when a pool is set) and puts them
/// back.
#[allow(clippy::too_many_arguments)]
fn pass_items(
    ctx: &PassCtx<'_>,
    axis: Axis,
    level: i8,
    geoms: &[Option<ItemGeom>],
    edit: &ItemEdit<'_>,
    adds: bool,
    tiles: &mut BTreeMap<TileId, Arc<Tile>>,
    result: &mut PassResult,
) {
    let dims = ctx.dims;
    let edge = u32::from(tile_edge(level));
    let filter = ctx.only_cell.is_some() || !ctx.levels.is_uniform();
    let (tu, tv) = dims.tile_counts(axis, level);
    let mut assignment: BTreeMap<TileId, Vec<u32>> = BTreeMap::new();
    let mut wanted: BTreeMap<TileId, bool> = BTreeMap::new();
    for (k, geom) in geoms.iter().enumerate() {
        let Some(geom) = geom else { continue };
        let w0 = dims.layer_of(axis, geom.along.0);
        let w1 = dims.layer_of(axis, geom.along.1);
        for u in geom.rect.a0 / edge..=geom.rect.a1 / edge {
            for v in geom.rect.b0 / edge..=geom.rect.b1 / edge {
                if u as i32 >= tu || v as i32 >= tv {
                    continue;
                }
                for w in w0..=w1 {
                    let id = TileId { axis, level, u: u as i32, v: v as i32, w };
                    if filter {
                        let keep = *wanted.entry(id).or_insert_with(|| {
                            let cell = cell_of_tile(&id);
                            ctx.only_cell.is_none_or(|c| c == cell) && ctx.levels.level(cell) == level
                        });
                        if !keep {
                            continue;
                        }
                    }
                    assignment.entry(id).or_default().push(k as u32);
                }
            }
        }
    }
    let mut work: Vec<(TileId, Arc<Tile>, Vec<u32>)> = Vec::with_capacity(assignment.len());
    for (id, items) in assignment {
        let tile = match tiles.remove(&id) {
            Some(tile) => tile,
            None if adds => Arc::new(fresh_tile(dims, id, None, ctx.version)),
            None => continue,
        };
        work.push((id, tile, items));
    }
    let max_len = ctx.max_len;
    let run = |item: &mut (TileId, Arc<Tile>, Vec<u32>)| {
        let tile = Arc::make_mut(&mut item.1);
        edit_tile(dims, tile, &item.2, geoms, edit, max_len)
    };
    // Handing a few tile edits to the pool costs more in wake-ups than the edits themselves.
    let tile_items: usize = work.iter().map(|(_, _, items)| items.len()).sum();
    let outcomes: Vec<TileOutcome> = match ctx.pool {
        Some(pool) if work.len() > 1 && tile_items >= MIN_POOLED_TILE_ITEMS => {
            use rayon::prelude::*;
            pool.install(|| work.par_iter_mut().map(run).collect())
        }
        _ => work.iter_mut().map(run).collect(),
    };
    for ((id, tile, _), outcome) in work.into_iter().zip(outcomes) {
        result.removed_um3 += outcome.removed_um3;
        result.added_um3 += outcome.added_um3;
        result.depth = result.depth.max(outcome.depth);
        result.rays_touched += outcome.rays_touched;
        result.partial |= outcome.partial;
        if outcome.changed {
            result.changed.push(id);
            let (lo, hi) = result.level_range.unwrap_or((level, level));
            result.level_range = Some((lo.min(level), hi.max(level)));
        }
        if !tile.is_default_empty() {
            tiles.insert(id, tile);
        }
    }
}

/// What is known about one lateral column of level rays of a vertical cylindrical body: the stamp ranges every
/// ray of the column shares, and the last ray edit (input, output) so a following ray of the column with the
/// same content, as in a block of uncut stock, takes the answer instead of repeating the edit. The edit is a
/// pure function of the ranges, the layer (one per tile) and the ray content, so the answer is identical.
struct ColumnCache {
    frustum: usize,
    ranges: Ranges,
    memo: bool,
    changed: bool,
    input: IntervalBuf,
    output: IntervalBuf,
}

impl ColumnCache {
    fn new(frustum: usize, ranges: Ranges) -> Self {
        Self { frustum, ranges, memo: false, changed: false, input: IntervalBuf::new(), output: IntervalBuf::new() }
    }

    /// `edit_from_ranges` on this column's ranges, answered from the last edit when the ray is the same.
    fn edit(&mut self, ray: &LayerRay, action: StampAction, current: &[Interval], buf: &mut IntervalBuf) -> bool {
        if self.memo && same(current, &self.input) {
            if self.changed {
                buf.clear();
                buf.extend_from_slice(&self.output);
            }
            return self.changed;
        }
        let changed = edit_from_ranges(ray, action, &self.ranges, current, buf);
        self.input.clear();
        self.input.extend_from_slice(current);
        self.output.clear();
        if changed {
            self.output.extend_from_slice(buf);
        }
        (self.memo, self.changed) = (true, changed);
        changed
    }
}

/// Ray state before an edit, for volume and depth bookkeeping (Z set).
#[derive(Clone, Copy)]
struct Before {
    length: f64,
    top: f32,
    bottom: f32,
}

/// Runs every item assigned to one tile, in item order.
fn edit_tile(
    dims: &LatticeDims,
    tile: &mut Tile,
    items: &[u32],
    geoms: &[Option<ItemGeom>],
    edit: &ItemEdit<'_>,
    max_len: usize,
) -> TileOutcome {
    let id = tile.id;
    let edge = u32::from(tile.edge());
    let (ta, tb) = (id.u as u32 * edge, id.v as u32 * edge);
    let layer = dims.layer_bounds(id.w);
    let subtract = match edit {
        ItemEdit::Stamps { action, .. } => matches!(action, StampAction::Subtract),
        ItemEdit::Boxes { add, .. } => add.is_none(),
    };
    let track = id.axis == Axis::Z;
    // The first state of every changed Z ray, recorded once per ray (`seen` marks the rays recorded).
    let mut before: Vec<(usize, Before)> = Vec::new();
    let mut seen = [0_u64; (crate::types::MAX_TILE_EDGE as usize).pow(2) / 64];
    let mut outcome = TileOutcome {
        changed: false,
        removed_um3: 0,
        added_um3: 0,
        depth: 0.0,
        rays_touched: 0,
        partial: false,
    };
    let mut buf = IntervalBuf::new();
    let mut ranges = Ranges::new();
    // Level rays through a cylindrical part of a vertical body: ranges per lateral column (`level_cylinder`).
    let mut column: Vec<Option<ColumnCache>> = Vec::new();
    let mut last_changed = None;
    // The content of a tile that was uniform before this edit expanded it.
    let mut expanded = None;
    for &k in items {
        let Some(geom) = geoms[k as usize] else { continue };
        if subtract {
            if matches!(tile.state, TileState::Uniform(None)) {
                break;
            }
            let (lo, hi) = (geom.along.0.max(layer.0) as f32, geom.along.1.min(layer.1) as f32);
            if !tile.hull.meets(lo, hi) {
                continue;
            }
        }
        let a0 = geom.rect.a0.max(ta);
        let a1 = geom.rect.a1.min(ta + edge - 1);
        let b0 = geom.rect.b0.max(tb);
        let b1 = geom.rect.b1.min(tb + edge - 1);
        if a0 > a1 || b0 > b1 {
            continue;
        }
        let reach = subtract.then(|| material_reach(geom.along, layer, dims.pitch / 4096.0));
        // The ray test below needs material strictly inside the reach; the tile hull bounds every ray's
        // material, so a tile whose hull misses the reach has no ray to look at (a flat floor already cut).
        if reach.is_some_and(|(s0, s1)| !(tile.hull.min < s1 && tile.hull.max > s0)) {
            continue;
        }
        // A vertical body meets a Z ray only inside its disc or stadium: rays outside it (the corners of the
        // item box) change nothing, so they skip the ray math. The pad covers the half-open query shift.
        let footprint = match edit {
            ItemEdit::Stamps { prepared, .. } if id.axis == Axis::Z => {
                prepared[k as usize].z_footprint(dims.pitch / 1024.0)
            }
            _ => None,
        };
        let (lateral_a, lateral_b) = {
            let (pa, pb) = id.axis.plane_axes();
            let p = dims.pitch_at(id.level);
            (pa.coord(dims.origin) + f64::from(a0) * p, pb.coord(dims.origin) + f64::from(b0) * p)
        };
        column.clear();
        if id.axis != Axis::Z && matches!(edit, ItemEdit::Stamps { .. }) {
            column.resize_with((a1 - a0 + 1) as usize, || None);
        }
        for b in b0..=b1 {
            for a in a0..=a1 {
                if let Some(footprint) = &footprint {
                    let p = dims.pitch_at(id.level);
                    if !footprint.contains(
                        lateral_a + f64::from(a - a0) * p,
                        lateral_b + f64::from(b - b0) * p,
                    ) {
                        continue;
                    }
                }
                let index = ((b - tb) * edge + (a - ta)) as usize;
                // A uniform tile is read as it is and made dense only by the first ray that changes:
                // most sweeps graze tiles they leave alone.
                let current: &[Interval] = match &tile.state {
                    TileState::Uniform(content) => content.as_slice(),
                    TileState::Dense(dense) => {
                        let head = dense.heads[index];
                        if !head.present() {
                            continue;
                        }
                        if head.len == 0 && reach.is_some() {
                            // An empty ray cannot meet the material a subtraction needs.
                            outcome.rays_touched += 1;
                            continue;
                        }
                        dense.ray(index)
                    }
                };
                outcome.rays_touched += 1;
                if let Some((s0, s1)) = reach {
                    if !current.iter().any(|iv| iv.lo < s1 && iv.hi > s0) {
                        continue;
                    }
                }
                let ray = LayerRay::new(dims, id.axis, id.level, a, b, id.w);
                let changed = match edit {
                    ItemEdit::Stamps { prepared, action } => {
                        let body = &prepared[k as usize];
                        let query = ray.ray_ref();
                        match (body.level_cylinder(&query), column.get_mut((a - a0) as usize)) {
                            (Some(frustum), Some(slot)) => {
                                if !matches!(slot, Some(held) if held.frustum == frustum) {
                                    body.ray_ranges(&query, ray.q, &mut ranges);
                                    *slot = Some(ColumnCache::new(frustum, ranges.clone()));
                                }
                                match slot {
                                    Some(cache) => cache.edit(&ray, *action, current, &mut buf),
                                    None => edit_from_ranges(&ray, *action, &ranges, current, &mut buf),
                                }
                            }
                            _ => stamp_ray_from(body, &ray, *action, &mut ranges, current, &mut buf),
                        }
                    }
                    ItemEdit::Boxes { boxes, add } => {
                        let Aabb { min, max } = boxes[k as usize];
                        buf.clear();
                        buf.extend_from_slice(current);
                        box_ray(dims, &ray, min, max, *add, &mut buf)
                    }
                };
                if !changed {
                    continue;
                }
                if let TileState::Uniform(content) = tile.state {
                    expanded.get_or_insert(content);
                    tile.ensure_dense();
                }
                let TileState::Dense(dense) = &mut tile.state else { continue };
                if track && seen[index / 64] & (1 << (index % 64)) == 0 {
                    seen[index / 64] |= 1 << (index % 64);
                    let old = dense.ray(index);
                    before.push((
                        index,
                        Before {
                            length: crate::ray_ops::total_length(old),
                            top: old.last().map_or(f32::NAN, |iv| iv.hi),
                            bottom: old.first().map_or(f32::NAN, |iv| iv.lo),
                        },
                    ));
                }
                if dense.write_ray(index, &buf, max_len).is_err() {
                    outcome.partial = true;
                    continue;
                }
                outcome.changed = true;
                last_changed = Some(index);
            }
        }
    }
    if !outcome.changed {
        // A tile this edit only looked at keeps its compact form, so equal material has equal representation.
        if let Some(content) = expanded {
            tile.state = TileState::Uniform(content);
        }
        return outcome;
    }
    if let TileState::Dense(dense) = &mut tile.state {
        if track {
            // Each ray stands for a square of its own level's pitch.
            let p = dims.pitch_at(id.level);
            let p2 = p * p;
            for (index, old) in &before {
                let new = dense.ray(*index);
                let delta = crate::ray_ops::total_length(new) - old.length;
                let um3 = libm::round(delta * p2 * 1e9) as i64;
                if um3 < 0 {
                    outcome.removed_um3 -= um3;
                } else {
                    outcome.added_um3 += um3;
                }
                if !old.top.is_nan() {
                    let after = new.last().map_or(old.bottom, |iv| iv.hi);
                    outcome.depth = outcome.depth.max(f64::from(old.top - after));
                }
            }
        }
        if dense.needs_compaction() {
            dense.compact();
        }
    }
    tile.try_collapse_hinted(last_changed);
    // A subtraction cannot widen the hull, so the scan may stop as soon as the old one is spanned again.
    let mut bounds = (layer.0 as f32, layer.1 as f32);
    if subtract {
        bounds = (bounds.0.max(tile.hull.min), bounds.1.min(tile.hull.max));
    }
    tile.refresh_hull_within(bounds);
    outcome
}

/// The part of a ray a subtraction of an item reaching `along` (mm along the ray) can touch, as the `f32`
/// bounds the stamp's hit test compares with (`stamp_ray_from`): every stamp range lies in `along` (the
/// item's box, padded by 1e-6 mm for rounding), snapping and the `f32` conversion are monotone, so a ray with
/// no material strictly inside these bounds cannot change and needs no ray math.
fn material_reach(along: (f64, f64), layer: (f64, f64), q: f64) -> (f32, f32) {
    let lo = crate::stamp::snap(along.0 - 1e-6, q).max(layer.0);
    let hi = crate::stamp::snap(along.1 + 1e-6, q).min(layer.1);
    (lo as f32, hi as f32)
}
