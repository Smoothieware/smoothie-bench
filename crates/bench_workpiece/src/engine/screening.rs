//! Safety checks that do not depend on the level (spec 12 section 12.9, plan 12 AR-12).
//!
//! [`TriDexelWorkpiece::sweep_overlaps`] first tests the stored tiles. A hit there is exact at any level,
//! because the rays of a coarse cell are an exact subset of the level-0 rays. A miss is only certain for
//! level-0 cells: in a coarser cell material can sit between the stored rays. For those cells this module
//! answers at level 0 through the confirmation cache (`confirm_cache.rs`), in three stages per 16 x 16 block
//! of level-0 Z rays under each body pose:
//!
//! 0. screening by the material ceiling: a pose wholly above the stock top and every additive op is clear;
//! 1. screening by the block's Z hull (its material as of the cached op, widened by the boxes of additive
//!    ops logged since): a pose whose Z range misses it is clear;
//! 2. the cached rays, when no additive op reached the block since they were brought up to date: they hold
//!    at least the current material, so a miss is clear;
//! 3. confirmation: the block is replayed to the newest op (only the ops logged since its last update) and
//!    the body ranges are tested against the exact rays.
//!
//! Every answer is exact (invariant I6): the cached rays are bit-identical to the ray oracle's.
//!
//! Assumed: the check lives in the engine (`sweep_overlaps`) rather than in a `bench_processes` screening
//! module, because every process safety check already goes through `sweep_overlaps`, so one exact query makes
//! all of them level independent at once; warnings therefore need no `confirmed` flag (always confirmed).
use super::confirm_cache::{Block, BlockKey, ConfirmCache, BLOCK_RAYS};
use super::ray_edit::{box_ray, initial_ray, stamp_ray, sweep_action, LayerRay};
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::ops::{EditOp, StampSweep};
use crate::resolution::geometry::{cells_in_range, cells_meeting, is_ray_in_level};
use crate::stamp::{BodyPose, PreparedBody, Ranges};
use crate::sweep::{plan_substeps, sweep_items};
use crate::types::{Axis, CellId, IntervalBuf, CELL_RAYS_AT_LEVEL_0};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Process-wide counters of the coarse-cell confirmation path (benchmark figures).
#[derive(Debug, Default)]
pub struct ScreeningCounters {
    /// Calls that reached the coarse-cell path.
    pub checks: AtomicU64,
    /// Nanoseconds spent in the coarse-cell path.
    pub nanos: AtomicU64,
    /// Blocks answered by the hull alone.
    pub hull_clears: AtomicU64,
    /// Blocks answered by stale cached rays (no additive op since).
    pub stale_clears: AtomicU64,
    /// Blocks brought up to date whole.
    pub updates: AtomicU64,
    /// Poses cleared by the material ceiling (above the stock top and every additive op).
    pub ceiling_clears: AtomicU64,
    /// Ops replayed into blocks.
    pub ops_replayed: AtomicU64,
    /// Blocks built from the initial shape.
    pub blocks_built: AtomicU64,
}

/// The counters.
pub static SCREENING: ScreeningCounters = ScreeningCounters {
    checks: AtomicU64::new(0),
    nanos: AtomicU64::new(0),
    hull_clears: AtomicU64::new(0),
    stale_clears: AtomicU64::new(0),
    updates: AtomicU64::new(0),
    ceiling_clears: AtomicU64::new(0),
    ops_replayed: AtomicU64::new(0),
    blocks_built: AtomicU64::new(0),
};

fn bump(counter: &AtomicU64, by: u64) {
    counter.fetch_add(by, Ordering::Relaxed);
}

/// Body ranges of one level-0 ray of a block: in-block ray index and ranges along Z.
// Flatten the ranges so a one-interval cut stores only its two endpoints and ray index.
type RayCuts = Vec<(usize, (f64, f64))>;

impl TriDexelWorkpiece {
    /// The exact level-0 answer for the coarse cells the sweep's poses meet, after the stored tiles missed.
    pub(crate) fn coarse_overlap(
        &self,
        sweep: &StampSweep,
        cutting_only: bool,
        poses: &[BodyPose],
    ) -> Result<bool, WorkpieceError> {
        let started = Instant::now();
        let result = self.coarse_overlap_inner(sweep, cutting_only, poses);
        bump(&SCREENING.checks, 1);
        bump(&SCREENING.nanos, u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX));
        result
    }

    fn coarse_overlap_inner(
        &self,
        sweep: &StampSweep,
        cutting_only: bool,
        poses: &[BodyPose],
    ) -> Result<bool, WorkpieceError> {
        let dims = self.dims;
        let last = (self.ops.len() as u64).saturating_sub(1);
        let reset = self.ops.last_reset_at_or_before(last);
        let mut cache = self.confirm_cache();
        cache.rebase(reset);
        let origin_z = dims.origin_along(Axis::Z);
        let ceiling = cache.material_ceiling(dims.extent_along(Axis::Z), origin_z);
        let mut cuts: RayCuts = Vec::new();
        for pose in poses {
            let bbox = sweep.body.world_aabb(pose, cutting_only);
            let Some((lo, hi)) = cells_meeting(&dims, &bbox) else { continue };
            let Some(rect) =
                dims.rays_in_rect(Axis::Z, 0, (bbox.min.x, bbox.min.y), (bbox.max.x, bbox.max.y))
            else {
                continue;
            };
            let z = (bbox.min.z - origin_z, bbox.max.z - origin_z);
            // Material never lies below the lattice nor above the ceiling (stock top and additive ops).
            if z.1 < 0.0 || z.0 > ceiling {
                bump(&SCREENING.ceiling_clears, 1);
                continue;
            }
            let mut body: Option<PreparedBody> = None;
            for cell in cells_in_range(lo, hi) {
                let level = self.levels.level(cell);
                if level <= 0 {
                    continue;
                }
                let base = |c: i32| (c.max(0) as u32) * u32::from(CELL_RAYS_AT_LEVEL_0);
                let (a0, a1) = (rect.a0.max(base(cell.x)), rect.a1.min(base(cell.x + 1).saturating_sub(1)));
                let (b0, b1) = (rect.b0.max(base(cell.y)), rect.b1.min(base(cell.y + 1).saturating_sub(1)));
                if a0 > a1 || b0 > b1 {
                    continue;
                }
                for by in b0 / BLOCK_RAYS..=b1 / BLOCK_RAYS {
                    for bx in a0 / BLOCK_RAYS..=a1 / BLOCK_RAYS {
                        let key = BlockKey { bx, by, w: cell.z };
                        let span = ((a0, a1), (b0, b1));
                        let probe = BlockProbe { key, cell, level, span, z };
                        let body =
                            body.get_or_insert_with(|| PreparedBody::new(&sweep.body, pose, cutting_only));
                        if self.block_hit(&mut cache, &probe, body, &mut cuts)? {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        Ok(false)
    }

    /// Whether the body meets material in the rays of one block (exact).
    fn block_hit(
        &self,
        cache: &mut ConfirmCache,
        probe: &BlockProbe,
        body: &PreparedBody,
        cuts: &mut RayCuts,
    ) -> Result<bool, WorkpieceError> {
        let key = probe.key;
        if !cache.contains(&key) {
            let block = self.block_initial(key, cache.reset().unwrap_or(0));
            bump(&SCREENING.blocks_built, 1);
            cache.insert(key, block);
        }
        let (x, y) = self.block_lateral(key);
        let through = cache.get_mut(&key).map_or(0, |b| b.through);
        let adds = cache.adds_after(through, x, y, self.dims.origin_along(Axis::Z));
        let Some(block) = cache.get_mut(&key) else { return Ok(false) };
        let hull = match (block.hull, adds) {
            (Some((lo, hi)), Some((add_lo, add_hi))) => Some((lo.min(add_lo), hi.max(add_hi))),
            (h, None) | (None, h) => h,
        };
        if !hull.is_some_and(|(lo, hi)| lo < probe.z.1 && hi > probe.z.0) {
            bump(&SCREENING.hull_clears, 1);
            return Ok(false);
        }
        self.block_cuts(probe, body, cuts, adds.is_none().then_some(block));
        if cuts.is_empty() {
            return Ok(false);
        }
        let touches = |block: &Block| cuts.iter().any(|(i, cut)| overlaps(&block.rays[*i], cut));
        if adds.is_none() && !touches(block) {
            bump(&SCREENING.stale_clears, 1);
            return Ok(false);
        }
        let last = (self.ops.len() as u64).saturating_sub(1);
        if block.through < last {
            self.update_block(block, key, probe.cell, last)?;
        }
        Ok(touches(block))
    }

    /// Body ranges of the block's level-0 rays inside the probe's span that are not stored at the cell's level.
    fn block_cuts(
        &self,
        probe: &BlockProbe,
        body: &PreparedBody,
        cuts: &mut RayCuts,
        superset: Option<&Block>,
    ) {
        cuts.clear();
        let BlockKey { bx, by, w } = probe.key;
        let ((a0, a1), (b0, b1)) = probe.span;
        let (ka, kb) = (bx * BLOCK_RAYS, by * BLOCK_RAYS);
        let mut ranges = Ranges::new();
        let first = LayerRay::new(&self.dims, Axis::Z, 0, ka, kb, w);
        let section = body.cylinder_section(first.ray_ref(), first.q, &mut ranges);
        if section.is_some() && ranges.is_empty() {
            return;
        }
        for b in b0.max(kb)..=b1.min(kb + BLOCK_RAYS - 1) {
            for a in a0.max(ka)..=a1.min(ka + BLOCK_RAYS - 1) {
                if is_ray_in_level(i64::from(a), i64::from(b), 0, probe.level) {
                    continue;
                }
                let index = ((b - kb) * BLOCK_RAYS + (a - ka)) as usize;
                // Without intervening additions, even a stale empty ray is still empty.
                if superset.is_some_and(|block| block.rays[index].is_empty()) {
                    continue;
                }
                let layer = LayerRay::new(&self.dims, Axis::Z, 0, a, b, w);
                let ray = layer.ray_ref();
                if let Some(section) = &section {
                    if !section.contains(ray.origin) {
                        continue;
                    }
                } else {
                    body.ray_ranges(&ray, layer.q, &mut ranges);
                }
                for &range in &ranges {
                    cuts.push((index, range));
                }
            }
        }
    }

    /// Lateral extent (X, Y in mm) of a block's ray positions.
    fn block_lateral(&self, key: BlockKey) -> ((f64, f64), (f64, f64)) {
        let (a, b) = (key.bx * BLOCK_RAYS, key.by * BLOCK_RAYS);
        let lo = self.dims.ray_position(Axis::Z, 0, a, b);
        let hi = self.dims.ray_position(Axis::Z, 0, a + BLOCK_RAYS - 1, b + BLOCK_RAYS - 1);
        ((lo.0, hi.0), (lo.1, hi.1))
    }

    /// The block's rays from the initial shape of the `Reset` at `reset`.
    fn block_initial(&self, key: BlockKey, reset: u64) -> Block {
        let shape = match self.ops.op(reset).as_deref() {
            Some(EditOp::Reset { shape }) => shape.clone(),
            _ => self.cfg.initial.clone(),
        };
        let mut rays = vec![IntervalBuf::new(); (BLOCK_RAYS * BLOCK_RAYS) as usize];
        self.for_block_rays(key, |i, layer| initial_ray(&self.dims, &shape, layer, &mut rays[i]));
        Block::new(reset, rays)
    }

    /// Calls `f` with the in-block index and layer ray of every block ray inside the lattice.
    fn for_block_rays(&self, key: BlockKey, mut f: impl FnMut(usize, &LayerRay)) {
        let (na, nb) = self.dims.ray_counts(Axis::Z, 0);
        let (ka, kb) = (key.bx * BLOCK_RAYS, key.by * BLOCK_RAYS);
        for b in kb..(kb + BLOCK_RAYS).min(nb) {
            for a in ka..(ka + BLOCK_RAYS).min(na) {
                let layer = LayerRay::new(&self.dims, Axis::Z, 0, a, b, key.w);
                f(((b - kb) * BLOCK_RAYS + (a - ka)) as usize, &layer);
            }
        }
    }

    /// The block's level-0 layer rays inside the lattice, with their in-block index.
    fn block_layer_rays(&self, key: BlockKey) -> Vec<(usize, LayerRay)> {
        let mut out = Vec::with_capacity((BLOCK_RAYS * BLOCK_RAYS) as usize);
        self.for_block_rays(key, |i, layer| out.push((i, *layer)));
        out
    }

    /// Replays the ops of `cell` logged after the block's `through` up to `last` into the block (op-major, in
    /// log order: the same per-ray sequence as the oracle).
    fn update_block(
        &self,
        block: &mut Block,
        key: BlockKey,
        cell: CellId,
        last: u64,
    ) -> Result<(), WorkpieceError> {
        bump(&SCREENING.updates, 1);
        let ((x0, x1), (y0, y1)) = self.block_lateral(key);
        let margin = self.dims.pitch;
        let lateral = ((x0 - margin, x1 + margin), (y0 - margin, y1 + margin));
        let layers = self.block_layer_rays(key);
        // Runs of collinear subtractions of one body replay as one sweep (see `merge_collinear`).
        let mut held: Option<(std::sync::Arc<EditOp>, u32)> = None;
        for index in self.index.ops(cell, Some(block.through), last) {
            let Some(entry) = self.ops.get(index) else {
                return Err(WorkpieceError::LogTruncated(format!("op {index} was dropped from the op log")));
            };
            if let Some(b) = entry.bbox.filter(|b| !b.is_empty()) {
                let ((lx0, lx1), (ly0, ly1)) = lateral;
                if b.max.x < lx0 || b.min.x > lx1 || b.max.y < ly0 || b.min.y > ly1 {
                    continue;
                }
            }
            if let Some((op, count)) = held.take() {
                if count < MERGE_MAX {
                    if let Some(merged) = merge_collinear(&op, &entry.op) {
                        held = Some((std::sync::Arc::new(merged), count + 1));
                        continue;
                    }
                }
                bump(&SCREENING.ops_replayed, 1);
                self.replay_into_block(&op, &layers, &mut block.rays);
            }
            if matches!(*entry.op, EditOp::Subtract { .. }) {
                held = Some((entry.op, 1));
            } else {
                bump(&SCREENING.ops_replayed, 1);
                self.replay_into_block(&entry.op, &layers, &mut block.rays);
            }
        }
        if let Some((op, _)) = held {
            bump(&SCREENING.ops_replayed, 1);
            self.replay_into_block(&op, &layers, &mut block.rays);
        }
        block.through = last;
        block.refresh_hull();
        Ok(())
    }

    /// Applies one op to every ray of a block, exactly as `oracle_step` applies it to one ray. A sweep item
    /// whose box misses every ray of the block (the per-ray test below, on the block's lateral extent) is
    /// skipped whole.
    fn replay_into_block(&self, op: &EditOp, layers: &[(usize, LayerRay)], rays: &mut [IntervalBuf]) {
        let dims = self.dims;
        match op {
            EditOp::Reset { shape } => {
                for (i, layer) in layers {
                    initial_ray(&dims, shape, layer, &mut rays[*i]);
                }
            }
            EditOp::SubtractBox { min, max } => {
                for (i, layer) in layers {
                    box_ray(&dims, layer, *min, *max, None, &mut rays[*i]);
                }
            }
            EditOp::SubtractBoxes { boxes } => {
                for bbox in boxes {
                    for (i, layer) in layers {
                        box_ray(&dims, layer, bbox.min, bbox.max, None, &mut rays[*i]);
                    }
                }
            }
            EditOp::AddBox { min, max, material, tag } => {
                for (i, layer) in layers {
                    box_ray(&dims, layer, *min, *max, Some((material.0, tag.0)), &mut rays[*i]);
                }
            }
            EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
                let Some(action) = sweep_action(op) else { return };
                let cutting_only = matches!(op, EditOp::Subtract { .. });
                let path = &sweep.path;
                let Ok(plan) = plan_substeps(
                    &path.start,
                    &path.end,
                    path.max_substep_mm,
                    dims.pitch,
                    sweep.body.bounding_radius(),
                ) else {
                    return;
                };
                let (pa, pb) = Axis::Z.plane_axes();
                let pad = dims.pitch * 1e-3;
                let (Some(first), Some(last)) = (layers.first(), layers.last()) else { return };
                let (lo, hi) = (first.1.lateral, last.1.lateral);
                let origin_z = dims.origin_along(Axis::Z);
                let mut ranges = Ranges::new();
                for (prepared, bbox) in sweep_items(&sweep.body, &path.start, &path.end, &plan, cutting_only)
                {
                    let (min_a, max_a) = (pa.coord(bbox.min) - pad, pa.coord(bbox.max) + pad);
                    let (min_b, max_b) = (pb.coord(bbox.min) - pad, pb.coord(bbox.max) + pad);
                    if hi.0 < min_a || lo.0 > max_a || hi.1 < min_b || lo.1 > max_b {
                        continue;
                    }
                    // A subtraction whose box (padded by a pitch, wider than any snap) misses all of a ray's
                    // material, or an empty ray, leaves the ray unchanged: skip the body-ray intersection.
                    let z_span = (bbox.min.z - origin_z - dims.pitch, bbox.max.z - origin_z + dims.pitch);
                    let section = prepared.cylinder_section(first.1.ray_ref(), first.1.q, &mut ranges);
                    for (i, layer) in layers {
                        let (la, lb) = layer.lateral;
                        if la >= min_a && la <= max_a && lb >= min_b && lb <= max_b {
                            if cutting_only {
                                let ray = &rays[*i];
                                let reaches = ray
                                    .iter()
                                    .any(|iv| f64::from(iv.lo) < z_span.1 && f64::from(iv.hi) > z_span.0);
                                if !reaches {
                                    continue;
                                }
                            }
                            if let Some(section) = &section {
                                if section.contains(layer.ray_ref().origin) {
                                    super::ray_edit::apply_ranges(layer, action, &ranges, &mut rays[*i]);
                                }
                            } else {
                                stamp_ray(&prepared, layer, action, &mut ranges, &mut rays[*i]);
                            }
                        }
                    }
                }
            }
            EditOp::Refixture { .. } | EditOp::LayerOp { .. } | EditOp::DeleteConnectedBody { .. } => {}
        }
    }

    /// Calls `f` with the level-0 Z rays of block `key`, brought up to the newest op through the confirmation
    /// cache (bit-identical to the ray oracle).
    ///
    /// # Errors
    /// `WP_LOG_TRUNCATED` when an op the block needs was dropped from the op log.
    pub(crate) fn with_confirmed_block<R>(
        &self,
        key: BlockKey,
        f: impl FnOnce(&[IntervalBuf]) -> R,
    ) -> Result<R, WorkpieceError> {
        let last = (self.ops.len() as u64).saturating_sub(1);
        let reset = self.ops.last_reset_at_or_before(last);
        let mut cache = self.confirm_cache();
        cache.rebase(reset);
        if !cache.contains(&key) {
            let block = self.block_initial(key, reset);
            bump(&SCREENING.blocks_built, 1);
            cache.insert(key, block);
        }
        let cell = CellId {
            x: (key.bx * BLOCK_RAYS / u32::from(CELL_RAYS_AT_LEVEL_0)) as i32,
            y: (key.by * BLOCK_RAYS / u32::from(CELL_RAYS_AT_LEVEL_0)) as i32,
            z: key.w,
        };
        let Some(block) = cache.get_mut(&key) else { return Ok(f(&[])) };
        if block.through < last {
            self.update_block(block, key, cell, last)?;
        }
        Ok(f(&block.rays))
    }

    /// Level-0 Z rays of a block straight from the cache (test support: compared with the oracle).
    ///
    /// # Errors
    /// As [`Self::with_confirmed_block`].
    #[doc(hidden)]
    pub fn confirm_block_rays(&self, bx: u32, by: u32, w: i32) -> Result<Vec<IntervalBuf>, WorkpieceError> {
        self.with_confirmed_block(BlockKey { bx, by, w }, <[IntervalBuf]>::to_vec)
    }
}

/// One block as seen by one body pose.
struct BlockProbe {
    key: BlockKey,
    cell: CellId,
    level: i8,
    /// Level-0 ray span of the pose box inside the cell: `((a0, a1), (b0, b1))`.
    span: ((u32, u32), (u32, u32)),
    /// Z range of the pose box, mm from the lattice origin.
    z: (f64, f64),
}

fn overlaps(buf: &IntervalBuf, &(r0, r1): &(f64, f64)) -> bool {
    buf.iter().any(|iv| f64::from(iv.lo) < r1 && f64::from(iv.hi) > r0)
}

/// Most sweeps replayed as one.
pub(super) const MERGE_MAX: u32 = 32;

/// The subtraction of `next` joined onto the subtraction `held` when it continues the same cut in a straight
/// line with the same body, tag, axis and roll (spec 11: coalescing): the same material leaves the ray, in one
/// pass over the body instead of one per segment.
pub(super) fn merge_collinear(held: &EditOp, next: &EditOp) -> Option<EditOp> {
    let (EditOp::Subtract { sweep: a }, EditOp::Subtract { sweep: b }) = (held, next) else { return None };
    let (pa, pb) = (&a.path, &b.path);
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-9;
    let direction = pa.end.position - pa.start.position;
    let step = pb.end.position - pb.start.position;
    let (len, step_len) = (direction.length(), step.length());
    let same = a.tag == b.tag
        && close(pa.max_substep_mm, pb.max_substep_mm)
        && (pa.end.position - pb.start.position).length() <= 1e-7
        && [pa.end.axis, pb.start.axis, pb.end.axis].iter().all(|axis| (*axis - pa.start.axis).length() <= 1e-9)
        && close(pa.start.roll, pa.end.roll)
        && close(pa.end.roll, pb.start.roll)
        && close(pb.start.roll, pb.end.roll)
        && len > 0.0
        && step_len > 0.0
        && direction.cross(step).length() <= 1e-6 * len * step_len
        && direction.dot(step) > 0.0
        && a.body == b.body;
    if !same {
        return None;
    }
    let mut sweep = a.clone();
    sweep.path.end = pb.end;
    Some(EditOp::Subtract { sweep })
}
