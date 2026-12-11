//! What each cell holds, for the planner and the memory estimate (plan 12 AR-10, AR-13).
use super::TriDexelWorkpiece;
use crate::resolution::budget::{CellInfo, DEFAULT_INTERVALS_PER_RAY, DEFAULT_SLOTS_PER_RAY};
use crate::resolution::geometry::{cell_counts, cell_of_tile, edge_rays};
use crate::resolution::planner::CellGrid;
use crate::tile::TileState;

impl TriDexelWorkpiece {
    /// The cell grid of the lattice.
    #[must_use]
    pub fn cell_grid(&self) -> CellGrid {
        CellGrid {
            origin: self.dims.origin,
            cell_edge_mm: self.dims.cell_side(),
            counts: cell_counts(&self.dims),
        }
    }

    /// One [`CellInfo`] per cell in the dense order of [`CellGrid::index`], with the level, the share of
    /// dense rays, intervals per dense ray and the share inside the bounds measured now; timers are zero.
    #[must_use]
    pub fn cell_measures(&self) -> Vec<CellInfo> {
        let grid = self.cell_grid();
        let s = grid.cell_edge_mm;
        let mut out: Vec<CellInfo> = (0..grid.len())
            .map(|i| {
                let c = grid.cell(i);
                let frac = |index: i32, extent: f64| ((extent - f64::from(index) * s) / s).clamp(0.0, 1.0);
                let e = self.dims.extent;
                let (fx, fy, fz) = (frac(c.x, e.x), frac(c.y, e.y), frac(c.z, e.z));
                CellInfo {
                    level: self.levels.level(c),
                    inside: ((fx * fy + fy * fz + fx * fz) / 3.0).max(1e-3),
                    ..CellInfo::default()
                }
            })
            .collect();
        let mut dense = vec![(0u64, 0u64, 0u64); out.len()];
        for (id, tile) in &self.tiles {
            if let TileState::Dense(d) = &tile.state {
                let i = grid.index(cell_of_tile(id));
                if let Some(slot) = dense.get_mut(i) {
                    slot.0 += d.heads.len() as u64;
                    slot.1 += u64::from(d.live);
                    slot.2 += d.pool.capacity() as u64;
                }
            }
        }
        for (info, (rays, intervals, slots)) in out.iter_mut().zip(dense) {
            if rays == 0 {
                continue;
            }
            let all = 3.0 * f64::from(edge_rays(info.level)).powi(2) * info.inside;
            info.dense_fraction = (rays as f64 / all).min(1.0);
            info.intervals_per_ray =
                if intervals == 0 { DEFAULT_INTERVALS_PER_RAY } else { intervals as f64 / rays as f64 };
            info.slots_per_ray = if slots == 0 { DEFAULT_SLOTS_PER_RAY } else { slots as f64 / rays as f64 };
        }
        out
    }
}
