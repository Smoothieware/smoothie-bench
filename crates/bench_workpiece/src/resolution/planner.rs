//! Resolution planner (spec 12 section 12.6, plan 12 AR-10): a pure function from the cells, the interests
//! and the policy to a level per cell and the ordered refine and coarsen jobs. No clocks, no I/O: the caller
//! passes the time and keeps the per-cell timers ([`CellInfo`]).
//!
//! Steps: finest wanted level wins per cell; hysteresis and the refine cooldown and coarsen delay; the 2:1
//! balance between face neighbours; the memory budget (display cells coarsen first, cells a non-display
//! interest asks for are never coarsened below it); job ordering.
use super::budget::{estimate_cell_bytes, CellInfo};
use super::interest::Interest;
use super::par;
use super::view::{level_of_raw, ViewState};
use crate::types::{Aabb, CellId};
use bench_types::resolution::{InterestSource, Region, ResolutionMode, ResolutionPolicy};
use glam::DVec3;

/// Job class: correctness interests (probe window, verification).
pub const CLASS_CORRECTNESS: u8 = 0;
/// Job class: tool tip.
pub const CLASS_TOOL: u8 = 1;
/// Job class: pins, exports, warning focus.
pub const CLASS_REQUEST: u8 = 2;
/// Job class: views and render cameras.
pub const CLASS_VIEW: u8 = 3;
/// Job class: background (nobody asks).
pub const CLASS_BACKGROUND: u8 = 4;

/// The cell grid of a workpiece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellGrid {
    /// Lattice origin, part frame, mm.
    pub origin: DVec3,
    /// Cell edge, mm.
    pub cell_edge_mm: f64,
    /// Cells along X, Y, Z.
    pub counts: [u32; 3],
}

impl CellGrid {
    /// Number of cells.
    #[must_use]
    pub fn len(&self) -> usize {
        self.counts.iter().map(|c| *c as usize).product()
    }

    /// Whether the grid has no cell.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Dense index of `cell` (X fastest).
    #[must_use]
    pub fn index(&self, cell: CellId) -> usize {
        let [nx, ny, _] = self.counts.map(|c| c as usize);
        cell.x as usize + nx * (cell.y as usize + ny * cell.z as usize)
    }

    /// Cell of a dense index.
    #[must_use]
    pub fn cell(&self, index: usize) -> CellId {
        let [nx, ny, _] = self.counts.map(|c| c as usize);
        CellId { x: (index % nx) as i32, y: ((index / nx) % ny) as i32, z: (index / (nx * ny)) as i32 }
    }

    /// Box of the cell at `index`.
    #[must_use]
    pub fn cell_box(&self, index: usize) -> Aabb {
        let c = self.cell(index);
        let min =
            self.origin + DVec3::new(f64::from(c.x), f64::from(c.y), f64::from(c.z)) * self.cell_edge_mm;
        Aabb { min, max: min + DVec3::splat(self.cell_edge_mm) }
    }

    /// Inclusive index range of the cells meeting `[min, max]`, clipped; `None` when it misses the grid.
    fn range(&self, min: DVec3, max: DVec3) -> Option<([usize; 3], [usize; 3])> {
        let lo = ((min - self.origin) / self.cell_edge_mm).floor();
        let hi = ((max - self.origin) / self.cell_edge_mm).floor();
        let mut first = [0usize; 3];
        let mut last = [0usize; 3];
        for axis in 0..3 {
            let top = f64::from(self.counts[axis]) - 1.0;
            let (from, to) = (lo[axis].max(0.0), hi[axis].min(top));
            if !(from.is_finite() && to.is_finite()) || from > to {
                return None;
            }
            first[axis] = from as usize;
            last[axis] = to as usize;
        }
        Some((first, last))
    }

    fn has_finer_neighbour(&self, i: usize, levels: &[i8]) -> bool {
        let [nx, ny, _] = self.counts.map(|v| v as usize);
        let slab = nx * ny;
        let x = i % nx;
        let y = (i / nx) % ny;
        let t = levels[i];
        // Dense X-major storage. Check row and slab boundaries before applying each stride.
        (x > 0 && levels[i - 1] < t)
            || (x + 1 < nx && levels.get(i + 1).is_some_and(|v| *v < t))
            || (y > 0 && levels[i - nx] < t)
            || (y + 1 < ny && levels.get(i + nx).is_some_and(|v| *v < t))
            || (i >= slab && levels[i - slab] < t)
            || levels.get(i + slab).is_some_and(|v| *v < t)
    }
}

/// Planner input.
#[derive(Clone, Copy, Debug)]
pub struct PlannerInput<'a> {
    /// Now, ms of wall time.
    pub now_ms: u64,
    /// Policy.
    pub policy: &'a ResolutionPolicy,
    /// Cell grid.
    pub grid: &'a CellGrid,
    /// One entry per cell, dense order of [`CellGrid::index`].
    pub cells: &'a [CellInfo],
    /// Active interests.
    pub interests: &'a [Interest],
    /// Bytes that count against the budget besides the tiles (op log, index).
    pub other_bytes: u64,
}

/// One level change to make.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelOrder {
    /// Cell.
    pub cell: CellId,
    /// Current level.
    pub from: i8,
    /// Planned level.
    pub to: i8,
    /// Job class (`CLASS_*`), lower first.
    pub class: u8,
    /// Screen pixels covered (views), for ordering.
    pub pixels: f64,
}

/// Planner output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolutionPlan {
    /// Planned level per cell (dense order).
    pub target: Vec<i8>,
    /// Refinements, highest priority first.
    pub refine: Vec<LevelOrder>,
    /// Coarsenings.
    pub coarsen: Vec<LevelOrder>,
    /// Cells that want a coarser level but wait for `coarsen_delay_ms` (the caller starts their timer).
    pub coarser_pending: Vec<usize>,
    /// Estimated bytes of the plan (tiles plus `other_bytes`).
    pub estimated_memory_bytes: u64,
    /// The plan does not fit the budget even after coarsening display cells.
    pub over_budget: bool,
}

/// Per-cell working state.
struct Want {
    raw: Vec<f64>,
    class: Vec<u8>,
    protect: Vec<i8>,
    pixels: Vec<f64>,
}

fn class_of(source: &InterestSource) -> u8 {
    match source {
        InterestSource::ProbeWindow(_) | InterestSource::Verification(_) => CLASS_CORRECTNESS,
        InterestSource::ToolTip(_) => CLASS_TOOL,
        InterestSource::UserPin(_) | InterestSource::Export(_) | InterestSource::WarningFocus(_) => {
            CLASS_REQUEST
        }
        InterestSource::ViewCamera(_) | InterestSource::RenderCamera(_) => CLASS_VIEW,
    }
}

fn gather(input: &PlannerInput, k_max: i8) -> Want {
    let count = input.grid.len();
    let policy = input.policy;
    let mut w = Want {
        // Filled in parallel: on a VM the page faults of fresh buffers are a large part of the cost.
        raw: par::map(count, |_| f64::from(policy.background_level.clamp(0, k_max))),
        class: par::map(count, |_| CLASS_BACKGROUND),
        protect: par::map(count, |_| k_max),
        pixels: par::map(count, |_| 0.0),
    };
    let offer = |w: &mut Want, i: usize, raw: f64, class: u8| {
        // Ties on the exact same raw level go to the higher-priority class (exact comparison intended).
        if raw.total_cmp(&w.raw[i]).then(class.cmp(&w.class[i])).is_lt() {
            w.raw[i] = raw;
            w.class[i] = class;
        }
        if class != CLASS_VIEW {
            w.protect[i] = w.protect[i].min(level_of_raw(raw, k_max));
        }
    };
    for interest in input.interests {
        let class = class_of(&interest.source);
        let fixed = f64::from(interest.wanted_level.clamp(0, k_max));
        match &interest.region {
            Region::Frustum { camera, viewport_px } => {
                let Some(view) = ViewState::new(camera, *viewport_px) else { continue };
                if class != CLASS_VIEW {
                    // A frustum with a correctness class (none today): the serial path that also sets `protect`.
                    for i in 0..count {
                        let bbox = input.grid.cell_box(i);
                        if let Some((raw, pixels)) =
                            view.raw_level(&bbox, policy.full_pitch_mm, policy.target_pixels_per_cell)
                        {
                            w.pixels[i] = w.pixels[i].max(pixels);
                            offer(&mut w, i, raw.clamp(0.0, f64::from(k_max)), class);
                        }
                    }
                    continue;
                }
                // One Z slab per task, dense order (X fastest) without an index division per cell. A view
                // interest never sets `protect`, so only raw, class and pixels change.
                let (g, [nx, ny, _]) = (input.grid, input.grid.counts.map(|c| c as usize));
                let top = f64::from(k_max);
                par::slabs(
                    nx * ny,
                    &mut w.raw,
                    &mut w.class,
                    &mut w.pixels,
                    |z, raw_s, class_s, pixels_s| {
                        for y in 0..ny {
                            let row = g.origin + DVec3::new(0.0, y as f64, z as f64) * g.cell_edge_mm;
                            for x in 0..nx {
                                let j = x + nx * y;
                                let min = DVec3::new(row.x + x as f64 * g.cell_edge_mm, row.y, row.z);
                                let bbox = Aabb { min, max: min + DVec3::splat(g.cell_edge_mm) };
                                if let Some((raw, pixels)) =
                                    view.raw_level(&bbox, policy.full_pitch_mm, policy.target_pixels_per_cell)
                                {
                                    pixels_s[j] = pixels_s[j].max(pixels);
                                    let raw = raw.clamp(0.0, top);
                                    if raw.total_cmp(&raw_s[j]).then(class.cmp(&class_s[j])).is_lt() {
                                        raw_s[j] = raw;
                                        class_s[j] = class;
                                    }
                                }
                            }
                        }
                    },
                );
            }
            Region::Aabb { min, max } => {
                let (min, max) = (DVec3::from_array(*min), DVec3::from_array(*max));
                for_cells(input.grid, min, max, |i| offer(&mut w, i, fixed, class));
            }
            Region::Sphere { center, radius } => {
                let c = DVec3::from_array(*center);
                let r = radius.max(0.0);
                for_cells(input.grid, c - DVec3::splat(r), c + DVec3::splat(r), |i| {
                    let b = input.grid.cell_box(i);
                    if (c.clamp(b.min, b.max) - c).length() <= r {
                        offer(&mut w, i, fixed, class);
                    }
                });
            }
        }
    }
    w
}

fn for_cells(grid: &CellGrid, min: DVec3, max: DVec3, mut f: impl FnMut(usize)) {
    let Some((a, b)) = grid.range(min, max) else { return };
    for z in a[2]..=b[2] {
        for y in a[1]..=b[1] {
            for x in a[0]..=b[0] {
                f(grid.index(CellId { x: x as i32, y: y as i32, z: z as i32 }));
            }
        }
    }
}

/// Integer target of one cell after hysteresis and the timers; whether it waits to coarsen.
fn settle(cell: &CellInfo, raw: f64, class: u8, p: &ResolutionPolicy, now_ms: u64, k_max: i8) -> (i8, bool) {
    let cur = cell.level;
    let floor = level_of_raw(raw, k_max);
    let view = class == CLASS_VIEW;
    let h = p.hysteresis_levels;
    if floor < cur {
        // Coarser than wanted: refine promptly (half the band for views), after the cooldown for views.
        if view
            && (f64::from(cur) - raw < 0.5 * h
                || now_ms.saturating_sub(cell.last_changed_ms) < u64::from(p.refine_cooldown_ms))
        {
            return (cur, false);
        }
        return (floor, false);
    }
    let want = if view { level_of_raw(raw - h, k_max).max(cur) } else { floor };
    if want > cur {
        let waited =
            cell.coarser_since_ms.is_some_and(|t| now_ms.saturating_sub(t) >= u64::from(p.coarsen_delay_ms));
        return if waited { (want, false) } else { (cur, true) };
    }
    (cur, false)
}

/// Lowers targets until face neighbours differ by at most one level. The result is the largest field not above
/// `target` with that property: `min_j (target[j] + L1 distance(i, j))`, an L1 distance transform, computed
/// exactly by a forward and a backward min-plus sweep along each axis (6 linear passes, O(cells)).
fn balance(grid: &CellGrid, target: &mut [i8]) {
    let [nx, ny, nz] = grid.counts.map(|c| c as usize);
    let slab = nx * ny;
    if target.len() < slab * nz || slab == 0 || nz == 0 {
        return;
    }
    // Row-wise min-plus step: `to[j] = min(to[j], from[j] + 1)` over whole contiguous rows (vectorizes).
    let step = |to: &mut [i8], from: &[i8]| {
        for (t, f) in to.iter_mut().zip(from) {
            *t = (*t).min(f.saturating_add(1));
        }
    };
    // X and Y sweeps stay inside one Z slab: slabs run in parallel.
    par::chunks(slab, &mut target[..slab * nz], |_, s| {
        for row in s.chunks_mut(nx) {
            for k in 1..nx {
                row[k] = row[k].min(row[k - 1].saturating_add(1));
            }
            for k in (0..nx - 1).rev() {
                row[k] = row[k].min(row[k + 1].saturating_add(1));
            }
        }
        for y in 1..ny {
            let (done, rest) = s.split_at_mut(y * nx);
            step(&mut rest[..nx], &done[(y - 1) * nx..]);
        }
        for y in (0..ny - 1).rev() {
            let (head, tail) = s.split_at_mut((y + 1) * nx);
            step(&mut head[y * nx..], &tail[..nx]);
        }
    });
    // Z sweeps: whole slabs at a time.
    for z in 1..nz {
        let (done, rest) = target.split_at_mut(z * slab);
        step(&mut rest[..slab], &done[(z - 1) * slab..]);
    }
    for z in (0..nz - 1).rev() {
        let (head, tail) = target.split_at_mut((z + 1) * slab);
        step(&mut head[z * slab..], &tail[..slab]);
    }
}

/// Coarsens display cells (fewest screen pixels first) one level at a time until the plan fits; returns the
/// estimate.
fn fit_budget(input: &PlannerInput, w: &Want, target: &mut [i8], k_max: i8, budget: u64) -> u64 {
    let cells = input.cells;
    let n = cells.len().min(target.len());
    let mut total: u64 = input.other_bytes + par::sum(n, |i| estimate_cell_bytes(&cells[i], target[i]));
    if budget == 0 || total <= budget {
        return total;
    }
    let mut order: Vec<usize> = (0..n).filter(|i| target[*i] < w.protect[*i]).collect();
    order.sort_by(|a, b| w.pixels[*a].total_cmp(&w.pixels[*b]).then(a.cmp(b)));
    loop {
        let mut changed = false;
        for &i in &order {
            if total <= budget {
                return total;
            }
            let t = target[i];
            if t >= w.protect[i] || t >= k_max {
                continue;
            }
            if input.grid.has_finer_neighbour(i, target) {
                continue; // 2:1 balance: a finer neighbour keeps this cell where it is
            }
            let before = estimate_cell_bytes(&cells[i], t);
            target[i] = t + 1;
            total = total - before + estimate_cell_bytes(&cells[i], t + 1);
            changed = true;
        }
        if !changed || total <= budget {
            return total;
        }
    }
}

/// The refine sort key of cell `index`: class, then pixels descending (`f64::total_cmp` order), then target
/// level, then the cell id (`CellId` orders by x, y, z; the low 48 bits hold that rank, `index_of_key` reads
/// the index back). Grids hold far fewer than 2^48 cells.
fn refine_key(grid: &CellGrid, class: u8, pixels: f64, to: i8, index: usize) -> u128 {
    let [_, ny, nz] = grid.counts.map(u64::from);
    let c = grid.cell(index);
    let rank = (c.x as u64 * ny + c.y as u64) * nz + c.z as u64;
    let bits = pixels.to_bits();
    let ordered = if bits >> 63 == 1 { !bits } else { bits | 1 << 63 };
    (u128::from(class) << 120)
        | (u128::from(!ordered) << 56)
        | (u128::from(to as u8 ^ 0x80) << 48)
        | u128::from(rank)
}

/// The cell index a `refine_key` was made from.
fn index_of_key(grid: &CellGrid, key: u128) -> usize {
    let [nx, ny, nz] = grid.counts.map(u64::from);
    let rank = (key & ((1 << 48) - 1)) as u64;
    let (x, y, z) = (rank / (ny * nz), (rank / nz) % ny, rank % nz);
    (x + nx * (y + ny * z)) as usize
}

/// Plans the level of every cell.
#[must_use]
pub fn plan(input: &PlannerInput) -> ResolutionPlan {
    plan_timed(input).0
}

/// [`plan`] plus the wall time of its phases in ms: gather, settle, balance, budget, orders (bench PG21).
#[must_use]
pub fn plan_timed(input: &PlannerInput) -> (ResolutionPlan, [f64; 5]) {
    let mut phases = [0.0; 5];
    let mut mark = std::time::Instant::now();
    let mut lap = |k: usize| {
        let now = std::time::Instant::now();
        phases[k] = now.duration_since(mark).as_secs_f64() * 1e3;
        mark = now;
    };
    let count = input.grid.len().min(input.cells.len());
    let policy = input.policy;
    let k_max = policy.k_max.clamp(0, super::geometry::COARSEST_LEVEL);
    if policy.mode == ResolutionMode::Full {
        let target = vec![0i8; count];
        let refine = (0..count)
            .filter(|i| input.cells[*i].level != 0)
            .map(|i| LevelOrder {
                cell: input.grid.cell(i),
                from: input.cells[i].level,
                to: 0,
                class: CLASS_BACKGROUND,
                pixels: 0.0,
            })
            .collect();
        let bytes = input.other_bytes + input.cells.iter().map(|c| estimate_cell_bytes(c, 0)).sum::<u64>();
        return (
            ResolutionPlan { target, refine, estimated_memory_bytes: bytes, ..ResolutionPlan::default() },
            phases,
        );
    }
    let w = gather(input, k_max);
    lap(0);
    let settled = par::map(count, |i| {
        let cell = &input.cells[i];
        let (t, pending) = if cell.busy && w.class[i] >= CLASS_REQUEST {
            (cell.level.min(w.protect[i]), false)
        } else {
            settle(cell, w.raw[i], w.class[i], policy, input.now_ms, k_max)
        };
        (t.min(w.protect[i]), pending)
    });
    let coarser_pending: Vec<usize> =
        settled.iter().enumerate().filter(|(_, s)| s.1).map(|(i, _)| i).collect();
    let mut target: Vec<i8> = settled.iter().map(|s| s.0).collect();
    lap(1);
    balance(input.grid, &mut target);
    lap(2);
    let budget = u64::from(policy.memory_budget_mb) * 1_000_000;
    let estimated_memory_bytes = fit_budget(input, &w, &mut target, k_max, budget);
    let over_budget = budget > 0 && estimated_memory_bytes > budget;
    lap(3);
    let order_of = |i: usize| LevelOrder {
        cell: input.grid.cell(i),
        from: input.cells[i].level,
        to: target[i],
        class: w.class[i],
        pixels: w.pixels[i],
    };
    let coarsen = par::filter_map(target.len(), |i| (target[i] > input.cells[i].level).then(|| order_of(i)));
    // Refinements sorted by class, pixels (most first), target level and cell id, through one `u128` key per
    // order (`refine_key`): the same order as comparing the fields, at a fraction of the cost.
    let mut keys = par::filter_map(target.len(), |i| {
        (target[i] < input.cells[i].level)
            .then(|| refine_key(input.grid, w.class[i], w.pixels[i], target[i], i))
    });
    par::sort(&mut keys, Ord::cmp);
    // Parallel as well: in sorted order every order reads the cells at a random index.
    let refine = par::map(keys.len(), |k| order_of(index_of_key(input.grid, keys[k])));
    lap(4);
    (ResolutionPlan { target, refine, coarsen, coarser_pending, estimated_memory_bytes, over_budget }, phases)
}

#[cfg(test)]
mod tests {
    use super::{index_of_key, refine_key, CellGrid};
    use glam::DVec3;

    #[test]
    fn finer_neighbours_share_exactly_one_face() {
        for counts in [[1, 1, 1], [1, 3, 2], [4, 1, 3], [3, 2, 1], [7, 3, 5]] {
            let grid = CellGrid { origin: DVec3::ZERO, cell_edge_mm: 25.6, counts };
            let mut levels = vec![2; grid.len()];
            for j in 0..grid.len() {
                levels[j] = 1;
                let b = grid.cell(j);
                for i in 0..grid.len() {
                    let a = grid.cell(i);
                    let distance = a.x.abs_diff(b.x) + a.y.abs_diff(b.y) + a.z.abs_diff(b.z);
                    assert_eq!(grid.has_finer_neighbour(i, &levels), distance == 1);
                }
                levels[j] = 2;
            }
        }
    }

    /// Sorting by `refine_key` gives the field order (class, pixels descending by `total_cmp`, target level,
    /// cell id) and the key gives the index back, on a lopsided grid with ties, zeros, negative zero and NaN.
    #[test]
    fn refine_keys_sort_like_the_fields() {
        let grid = CellGrid { origin: DVec3::ZERO, cell_edge_mm: 25.6, counts: [7, 3, 5] };
        let pixels = [0.0, -0.0, 1.5, 1.5, 1e9, f64::NAN, 3.25, 0.5];
        let mut rows: Vec<(u8, f64, i8, usize)> = (0..grid.len())
            .map(|i| ((i % 3) as u8, pixels[i % pixels.len()], (i % 4) as i8 - 1, i))
            .collect();
        let mut keys: Vec<u128> = rows.iter().map(|r| refine_key(&grid, r.0, r.1, r.2, r.3)).collect();
        keys.sort_unstable();
        rows.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.total_cmp(&a.1))
                .then(a.2.cmp(&b.2))
                .then(grid.cell(a.3).cmp(&grid.cell(b.3)))
        });
        let from_keys: Vec<usize> = keys.iter().map(|k| index_of_key(&grid, *k)).collect();
        let from_fields: Vec<usize> = rows.iter().map(|r| r.3).collect();
        assert_eq!(from_keys, from_fields);
    }
}
