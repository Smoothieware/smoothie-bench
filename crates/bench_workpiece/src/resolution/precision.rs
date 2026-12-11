//! Sparse refinement of the nested engine-tile lattice for probe display.
use super::geometry::{cell_of_tile, CellLevels, COARSEST_LEVEL};
use crate::lattice::LatticeDims;
use crate::types::{tile_edge, Aabb, Axis, TileId};
use glam::DVec3;
use std::collections::BTreeSet;

/// The lowest supported indexable precision-window lattice level.
pub const MIN_PRECISION_LEVEL: i8 = -8;

/// Probe window in the workpiece frame. The bounds include the probe ball and the motion lookahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrecisionRequest {
    /// Point retained when the window needs to shrink.
    pub anchor: DVec3,
    /// Requested bounds.
    pub bounds: Aabb,
    /// Snapped negative level.
    pub level: i8,
    /// Total allocated ray capacity.
    pub ray_limit: usize,
}

/// Complete sparse replacement for the affected base tiles. Coverage includes empty leaves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrecisionPlan {
    leaves: BTreeSet<TileId>,
    splits: BTreeSet<TileId>,
    replaced: BTreeSet<TileId>,
    rays: usize,
    regions: Vec<PrecisionRegion>,
}

/// Effective bounds and requested level of a participating interest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrecisionRegion {
    /// Index in the ordered request list.
    pub request: usize,
    /// Clipped bounds retained at the requested level.
    pub bounds: Aabb,
    /// Finest level requested in these bounds.
    pub level: i8,
}

impl PrecisionPlan {
    /// Overlay leaves, including the halo required by the 2:1 rule.
    pub fn leaves(&self) -> impl Iterator<Item = TileId> + '_ {
        self.leaves.iter().copied()
    }

    /// Base tiles fully covered by overlay leaves. Every other base tile retains its level.
    pub fn replaced(&self) -> impl Iterator<Item = TileId> + '_ {
        self.replaced.iter().copied()
    }

    /// Whether this leaf is in the computed precision window.
    #[must_use]
    pub fn contains(&self, id: &TileId) -> bool {
        self.leaves.contains(id)
    }

    /// Whether the precision window provides every tile within this base tile's footprint.
    #[must_use]
    pub fn replaces(&self, id: &TileId) -> bool {
        self.replaced.contains(id)
    }

    /// Tile capacities are counted in all three sets, including empty and edge slots.
    #[must_use]
    pub fn rays(&self) -> usize {
        self.rays
    }

    /// Clipped bounds requested at the fine level after shrinking.
    #[must_use]
    pub fn bounds(&self) -> Option<Aabb> {
        self.regions
            .iter()
            .map(|region| region.bounds)
            .reduce(|a, b| Aabb { min: a.min.min(b.min), max: a.max.max(b.max) })
    }

    /// The actual sparse regions, which may have uncovered space between them.
    #[must_use]
    pub fn regions(&self) -> &[PrecisionRegion] {
        &self.regions
    }

    /// Plans a single interest.
    #[must_use]
    pub fn build(dims: &LatticeDims, levels: &CellLevels, request: PrecisionRequest) -> Self {
        Self::build_many(dims, levels, &[request], request.ray_limit)
    }

    /// Builds one balanced lattice. It reserves an anchor for each interest before expanding the
    /// retained regions with the remaining capacity. Overlap and transitions count only once.
    #[must_use]
    pub fn build_many(
        dims: &LatticeDims,
        levels: &CellLevels,
        requests: &[PrecisionRequest],
        ray_limit: usize,
    ) -> Self {
        let eligible: Vec<_> = requests
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, request)| {
                (MIN_PRECISION_LEVEL..0).contains(&request.level)
                    && request.anchor.is_finite()
                    && request.bounds.min.is_finite()
                    && request.bounds.max.is_finite()
                    && request.bounds.min.cmple(request.anchor).all()
                    && request.bounds.max.cmpge(request.anchor).all()
                    && request.bounds.min.cmple(dims.origin + dims.extent).all()
                    && request.bounds.max.cmpge(dims.origin).all()
            })
            .collect();
        let mut plan = PrecisionPlan::default();
        let mut retained = Vec::new();
        for (request_index, request) in eligible {
            let planner = Planner {
                dims,
                levels,
                level: request.level,
                ray_limit: plan.rays.saturating_add(request.ray_limit).min(ray_limit),
            };
            let anchor = request.anchor.clamp(dims.origin, dims.origin + dims.extent);
            let point = Aabb { min: anchor, max: anchor };
            if let Some(next) = planner.extend(&plan, request_index, point) {
                if next.regions.len() > plan.regions.len() {
                    retained.push((request_index, request, next.rays - plan.rays));
                    plan = next;
                }
            }
        }
        for (index, &(request_index, request, reserved)) in retained.iter().enumerate() {
            let share = (ray_limit - plan.rays) / (retained.len() - index);
            let planner = Planner {
                dims,
                levels,
                level: request.level,
                ray_limit: plan.rays + share.min(request.ray_limit - reserved),
            };
            plan = planner.fit(plan, request_index, request);
        }
        plan
    }
}

struct Planner<'a> {
    dims: &'a LatticeDims,
    levels: &'a CellLevels,
    level: i8,
    ray_limit: usize,
}

impl Planner<'_> {
    fn fit(&self, base: PrecisionPlan, request_index: usize, request: PrecisionRequest) -> PrecisionPlan {
        if let Some(full) = self.extend(&base, request_index, request.bounds) {
            return full;
        }
        let anchor = request.anchor.clamp(self.dims.origin, self.dims.origin + self.dims.extent);
        let point = Aabb { min: anchor, max: anchor };
        let Some(mut best) = self.extend(&base, request_index, point) else { return base };
        let mut low = 0.0;
        let mut high = 1.0;
        for _ in 0..10 {
            let scale = f64::midpoint(low, high);
            let bounds = Aabb {
                min: anchor.lerp(request.bounds.min, scale).min(anchor),
                max: anchor.lerp(request.bounds.max, scale).max(anchor),
            };
            if let Some(plan) = self.extend(&base, request_index, bounds) {
                best = plan;
                low = scale;
            } else {
                high = scale;
            }
        }
        best
    }

    #[allow(clippy::many_single_char_names)] // Conventional geometry names (plane axes a, b; tile ranges u, v, w).
    fn extend(&self, base: &PrecisionPlan, request: usize, bounds: Aabb) -> Option<PrecisionPlan> {
        let min = (bounds.min - self.dims.origin).max(DVec3::ZERO);
        let max = (bounds.max - self.dims.origin).min(self.dims.extent);
        let mut plan = base.clone();
        let mut covered = false;
        let tile_width = self.dims.pitch_at(self.level) * f64::from(tile_edge(self.level));
        for axis in Axis::ALL {
            let (a, b) = axis.plane_axes();
            let u = (a.coord(min) / tile_width).floor() as i32..=(a.coord(max) / tile_width).floor() as i32;
            let v = (b.coord(min) / tile_width).floor() as i32..=(b.coord(max) / tile_width).floor() as i32;
            let w = self.dims.layer_of(axis, axis.coord(min))..=self.dims.layer_of(axis, axis.coord(max));
            let tile_count = (*u.end() - *u.start() + 1) as u64
                * (*v.end() - *v.start() + 1) as u64
                * (*w.end() - *w.start() + 1) as u64;
            if tile_count.saturating_mul(ray_capacity(self.level) as u64) > self.ray_limit as u64 {
                return None;
            }
            for w in w {
                for v in v.clone() {
                    for u in u.clone() {
                        while let Some(tile) = self.leaf(&plan, axis, u, v, w) {
                            covered = true;
                            if tile.level <= self.level {
                                break;
                            }
                            self.split(&mut plan, tile)?;
                        }
                    }
                }
            }
        }
        if covered {
            let region = PrecisionRegion {
                request,
                bounds: Aabb { min: min + self.dims.origin, max: max + self.dims.origin },
                level: self.level,
            };
            if let Some(previous) = plan.regions.iter_mut().find(|region| region.request == request) {
                *previous = region;
            } else {
                plan.regions.push(region);
            }
        }
        Some(plan)
    }

    /// Looks up a leaf by the indices of a tile at the requested finest level.
    fn leaf(&self, plan: &PrecisionPlan, axis: Axis, u: i32, v: i32, w: i32) -> Option<TileId> {
        let point = TileId { axis, level: self.level, u, v, w };
        if !self.dims.contains_tile(&point) {
            return None;
        }
        let base = self.levels.level(cell_of_tile(&point)).clamp(0, COARSEST_LEVEL);
        for level in (self.level..=base).rev() {
            let shift = i32::from(level.min(3) - self.level);
            let tile = TileId { axis, level, u: u >> shift, v: v >> shift, w };
            if level == self.level || !plan.splits.contains(&tile) {
                return Some(tile);
            }
        }
        None
    }

    fn split(&self, plan: &mut PrecisionPlan, tile: TileId) -> Option<()> {
        // A coarser neighbor overlaps the entire edge (or the projected footprint on the next
        // layer), so one interior address per face finds every neighbor that needs balancing.
        let scale = 1 << (tile.level.min(3) - self.level);
        let u = tile.u * scale;
        let v = tile.v * scale;
        for (u, v, w) in [
            (u - 1, v, tile.w),
            (u + scale, v, tile.w),
            (u, v - 1, tile.w),
            (u, v + scale, tile.w),
            (u, v, tile.w - 1),
            (u, v, tile.w + 1),
        ] {
            if let Some(neighbor) = self.leaf(plan, tile.axis, u, v, w) {
                if neighbor.level > tile.level {
                    self.split(plan, neighbor)?;
                }
            }
        }
        if plan.leaves.remove(&tile) {
            plan.rays -= ray_capacity(tile.level);
        } else {
            plan.replaced.insert(tile);
        }
        plan.splits.insert(tile);
        let (u, v, width) = if tile.level > 3 { (tile.u, tile.v, 1) } else { (tile.u * 2, tile.v * 2, 2) };
        for u in u..u + width {
            for v in v..v + width {
                let child = TileId { level: tile.level - 1, u, v, ..tile };
                if self.dims.contains_tile(&child) {
                    plan.leaves.insert(child);
                    plan.rays += ray_capacity(child.level);
                }
            }
        }
        (plan.rays <= self.ray_limit).then_some(())
    }
}

fn ray_capacity(level: i8) -> usize {
    usize::from(tile_edge(level)).pow(2)
}
