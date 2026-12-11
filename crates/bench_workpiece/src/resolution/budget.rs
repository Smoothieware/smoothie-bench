//! Memory accounting (plan 12 AR-13, spec 11 cost model): the bytes a cell would take at a level, from what
//! the cell holds now. A tile costs 64 bytes plus, when dense, 8 bytes per ray head and 12 bytes per reserved
//! interval slot (a dense tile reserves slack beyond the live intervals, so slots are measured, not derived).
use super::geometry::{edge_rays, tiles_per_cell_edge};

/// Fixed bytes of one engine tile (id, version, state).
pub const TILE_BYTES: f64 = 64.0;
/// Bytes of one ray head in a dense tile.
pub const HEAD_BYTES: f64 = 8.0;
/// Bytes of one interval.
pub const INTERVAL_BYTES: f64 = 12.0;
/// Intervals per ray assumed for a cell with no measurement.
pub const DEFAULT_INTERVALS_PER_RAY: f64 = 1.2;
/// Reserved interval slots per ray assumed for a cell with no measurement (live plus one slack slot).
pub const DEFAULT_SLOTS_PER_RAY: f64 = DEFAULT_INTERVALS_PER_RAY + 1.0;

/// What a cell holds now, as the planner and the estimator see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellInfo {
    /// Current level.
    pub level: i8,
    /// Last level change, ms of wall time (0: never).
    pub last_changed_ms: u64,
    /// Since when the planner has wanted this cell coarser (`None`: it does not), ms.
    pub coarser_since_ms: Option<u64>,
    /// Share of the cell's rays that sit in dense tiles (0 for a cell nobody edited).
    pub dense_fraction: f64,
    /// Intervals per ray in the dense tiles.
    pub intervals_per_ray: f64,
    /// Reserved interval slots per ray in the dense tiles (pool capacity over ray heads).
    pub slots_per_ray: f64,
    /// Share of the cell inside the workpiece bounds (edge cells are partial).
    pub inside: f64,
    /// A refinement of this cell keeps being overtaken by edits (spec 12.18): do not ask again for now.
    pub busy: bool,
}

impl Default for CellInfo {
    fn default() -> Self {
        Self {
            level: 0,
            last_changed_ms: 0,
            coarser_since_ms: None,
            dense_fraction: 0.0,
            intervals_per_ray: DEFAULT_INTERVALS_PER_RAY,
            slots_per_ray: DEFAULT_SLOTS_PER_RAY,
            inside: 1.0,
            busy: false,
        }
    }
}

/// Estimated bytes of `cell` at `level` (three dexel sets).
#[must_use]
pub fn estimate_cell_bytes(cell: &CellInfo, level: i8) -> u64 {
    let tiles = 3.0 * f64::from(tiles_per_cell_edge(level)).powi(2);
    let rays = 3.0 * f64::from(edge_rays(level)).powi(2) * cell.inside;
    let dense = rays
        * cell.dense_fraction.clamp(0.0, 1.0)
        * (HEAD_BYTES + INTERVAL_BYTES * cell.slots_per_ray.max(cell.intervals_per_ray));
    (tiles * TILE_BYTES * cell.inside.max(0.05) + dense).round() as u64
}

/// Estimated bytes of every cell at the levels of `levels` (same order as `cells`).
#[must_use]
pub fn estimate_workpiece_bytes(cells: &[CellInfo], levels: &[i8]) -> u64 {
    cells.iter().zip(levels).map(|(c, l)| estimate_cell_bytes(c, *l)).sum()
}

/// Memory figures of one workpiece, bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryLedger {
    /// Tiles.
    pub tiles: u64,
    /// Resident op log.
    pub op_log: u64,
    /// Per-cell op index.
    pub op_index: u64,
}

impl MemoryLedger {
    /// Everything that counts against the budget.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.tiles + self.op_log + self.op_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coarser_level_costs_a_quarter_of_the_rays() {
        let cell = CellInfo { dense_fraction: 1.0, ..CellInfo::default() };
        let l0 = estimate_cell_bytes(&cell, 0) as f64;
        let l1 = estimate_cell_bytes(&cell, 1) as f64;
        assert!((l0 / l1 - 4.0).abs() < 0.05, "{l0} / {l1}");
        let untouched = CellInfo::default();
        assert_eq!(estimate_cell_bytes(&untouched, 0), 3 * 64 * 64, "uniform tiles only");
        assert!(estimate_cell_bytes(&untouched, 4) < estimate_cell_bytes(&untouched, 0));
    }
}
