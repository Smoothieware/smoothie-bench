//! Copy a workpiece publication, then contour outside the reader epoch.
mod cache;
mod chunks;

use bench_types::workpiece::WorkpieceSummary;
use bench_workpiece::lattice::LatticeDims;
use bench_workpiece::resolution::geometry::{cell_of_tile, COARSEST_LEVEL};
use bench_workpiece::resolution::view::{level_of_raw, ViewState};
use bench_workpiece::shm::store_reader::StoreReader;
use bench_workpiece::shm::surface::SurfaceMesh;
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{Aabb, TileId};
pub use cache::TileCache;
pub use chunks::MeshCache;
use glam::DVec3;
use std::sync::Arc;

/// A surface and the source publication facts for the HTTP response.
pub struct WorkpieceMesh {
    /// Visible workpiece chunks in the part frame.
    pub meshes: Vec<Arc<SurfaceMesh>>,
    /// Source workpiece epoch.
    pub epoch: u32,
    /// Source versions.
    pub versions: [u64; 2],
    /// Source refinement levels.
    pub levels: [i8; 2],
    /// Contour lattice.
    pub mesh_level: i8,
    /// Whether publication changed during the tile copy.
    pub stable: bool,
    /// Whether visible tiles and the mesh met the requested pixel footprint.
    pub resolution_complete: bool,
    /// Bounds of visible stock cells, in the part frame.
    pub visible_bounds: Option<Aabb>,
    /// Unchanged private tile records reused by this request.
    pub tile_cache_hits: u64,
    /// Bytes copied from the shared store for this request.
    pub tile_bytes_copied: usize,
    /// Whether the contour was reused.
    pub mesh_cache_hit: bool,
}

/// Copy current tiles and extract a bounded triangle mesh.
pub fn copy_mesh(
    caches: (&mut TileCache, &mut MeshCache),
    store: &StoreReader,
    summary: &WorkpieceSummary,
    view: &ViewState,
    full: bool,
    target_pixels: f64,
) -> Result<WorkpieceMesh, String> {
    let bounds =
        Aabb { min: DVec3::from_array(summary.bounds_min_mm), max: DVec3::from_array(summary.bounds_max_mm) };
    let dims =
        LatticeDims::new(bounds.min, bounds.max, summary.full_pitch_mm).map_err(|error| error.to_string())?;
    let (tile_cache, mesh_cache) = caches;
    let halo = DVec3::splat(dims.cell_side() / 4.0);
    let copied = tile_cache.acquire(store, summary.epoch, |id| {
        let cell = cell_bounds(&dims, id);
        view.sees(&Aabb { min: cell.min - halo, max: cell.max + halo })
    })?;
    let views: Vec<&dyn TileView> =
        copied.records.iter().map(|record| record.as_ref() as &dyn TileView).collect();
    let mut visible_min = COARSEST_LEVEL;
    let mut visible_max = -8;
    let mut target_level = COARSEST_LEVEL;
    let mut tiles_ready = true;
    let mut visible_bounds: Option<Aabb> = None;
    for tile in &views {
        let id = tile.id();
        let cell_bounds = cell_bounds(&dims, &id);
        if let Some((raw, _)) = view.raw_level(&cell_bounds, summary.full_pitch_mm, target_pixels) {
            visible_bounds = Some(match visible_bounds {
                Some(region) => {
                    Aabb { min: region.min.min(cell_bounds.min), max: region.max.max(cell_bounds.max) }
                }
                None => cell_bounds,
            });
            let needed = if full { 0 } else { level_of_raw(raw, COARSEST_LEVEL) };
            target_level = target_level.min(needed);
            visible_min = visible_min.min(id.level);
            visible_max = visible_max.max(id.level);
            tiles_ready &= id.level <= needed;
        }
    }
    let levels = if visible_min <= visible_max { [visible_min, visible_max] } else { [0, 0] };
    let versions = [
        views.iter().map(|tile| tile.version()).min().unwrap_or(summary.version),
        views.iter().map(|tile| tile.version()).max().unwrap_or(summary.version),
    ];
    let mut level = target_level.max(levels[0]).max(0);
    let extraction = visible_bounds.map_or(bounds, |visible| Aabb {
        min: (visible.min - halo).max(bounds.min),
        max: (visible.max + halo).min(bounds.max),
    });
    let views = if visible_bounds.is_some() { views.as_slice() } else { &[] };
    // The contour owns [min, max) at internal seams. Include the exterior surface at the stock maximum.
    let extraction =
        Aabb { min: extraction.min, max: DVec3::from_array(extraction.max.to_array().map(f64::next_up)) };
    mesh_cache.set_source(store.store_id(), summary.epoch, bounds, summary.full_pitch_mm);
    loop {
        if let Some((meshes, mesh_cache_hit)) =
            mesh_cache.extract(views, &dims, level, summary.epoch, extraction)
        {
            return Ok(WorkpieceMesh {
                meshes,
                epoch: summary.epoch,
                versions,
                levels: if visible_bounds.is_some() {
                    [levels[0].max(level), levels[1].max(level)]
                } else {
                    [0, 0]
                },
                mesh_level: level,
                stable: copied.stable,
                resolution_complete: tiles_ready && level <= target_level,
                visible_bounds,
                tile_cache_hits: copied.hits,
                tile_bytes_copied: copied.copied_bytes,
                mesh_cache_hit,
            });
        }
        if level >= COARSEST_LEVEL {
            return Err("workpiece exceeds the renderer contour limit".into());
        }
        level += 1;
    }
}

fn cell_bounds(dims: &LatticeDims, tile: &TileId) -> Aabb {
    let cell = cell_of_tile(tile);
    let edge = dims.cell_side();
    let min = dims.origin + DVec3::new(f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)) * edge;
    Aabb { min, max: min + DVec3::splat(edge) }
}
