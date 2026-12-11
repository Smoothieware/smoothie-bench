//! Keep bounded, independently reusable contours keyed by local tile versions.
use bench_workpiece::lattice::LatticeDims;
use bench_workpiece::shm::contour::contour_region_bounded;
use bench_workpiece::shm::surface::SurfaceMesh;
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{tile_edge, Aabb, TileId};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const CHUNK_RAYS: f64 = 64.0;
const MAX_DRAW_INDICES: usize = 3_000_000;
const MAX_CHUNKS: usize = 2_048;
const MAX_CONTOUR_CANDIDATES: usize = 250_000;
const MAX_CACHED_BYTES: usize = 256 * 1024 * 1024;

type Chunk = (i8, [i32; 3]);

#[derive(PartialEq)]
struct Source {
    store: u64,
    epoch: u32,
    bounds: Aabb,
    pitch_mm: f64,
}

/// Private regional contours. Each crossing is assigned to exactly one half-open chunk.
#[derive(Default)]
pub struct MeshCache {
    source: Option<Source>,
    chunks: HashMap<Chunk, CachedChunk>,
    oldest: BTreeSet<(u64, Chunk)>,
    tick: u64,
    bytes: usize,
}

struct CachedChunk {
    region: Aabb,
    tiles: Vec<(TileId, u64)>,
    mesh: Arc<SurfaceMesh>,
    used: u64,
    bytes: usize,
}

impl MeshCache {
    pub(super) fn set_source(&mut self, store: u64, epoch: u32, bounds: Aabb, pitch_mm: f64) {
        let source = Source { store, epoch, bounds, pitch_mm };
        if self.source.as_ref() != Some(&source) {
            *self = Self { source: Some(source), ..Self::default() };
        }
    }

    pub(super) fn extract(
        &mut self,
        views: &[&dyn TileView],
        dims: &LatticeDims,
        level: i8,
        epoch: u32,
        bounds: Aabb,
    ) -> Option<(Vec<Arc<SurfaceMesh>>, bool)> {
        let step = dims.pitch_at(level) * CHUNK_RAYS;
        let envelopes: Vec<_> = views.iter().map(|view| tile_bounds(dims, view.id())).collect();
        let halo = DVec3::splat(
            views.iter().map(|tile| dims.pitch_at(tile.id().level)).fold(dims.pitch_at(level), f64::max)
                * 3.0,
        );
        let mut chunks: BTreeMap<[i32; 3], Vec<&dyn TileView>> = BTreeMap::new();
        for (envelope, &view) in envelopes.iter().zip(views) {
            let min = ((envelope.min - halo).max(bounds.min) - dims.origin) / step;
            let max = ((envelope.max + halo).min(bounds.max) - dims.origin) / step;
            let [x0, y0, z0] = min.floor().as_ivec3().to_array();
            let [x1, y1, z1] = max.floor().as_ivec3().to_array();
            for z in z0..=z1 {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        chunks.entry([x, y, z]).or_default().push(view);
                        if chunks.len() > MAX_CHUNKS {
                            return None;
                        }
                    }
                }
            }
        }
        let mut reused = !chunks.is_empty();
        let mut indices = 0usize;
        let mut result = Vec::new();
        for (coords, mut views) in chunks {
            let chunk = (level, coords);
            let offset = DVec3::from_array(coords.map(f64::from)) * step;
            let min = (dims.origin + offset).max(bounds.min);
            let max = (dims.origin + offset + DVec3::splat(step)).min(bounds.max);
            if min.cmpge(max).any() {
                continue;
            }
            views.sort_unstable_by_key(|view| view.id());
            let tiles = views.iter().map(|view| (view.id(), view.version())).collect::<Vec<_>>();
            let region = Aabb { min, max };
            let mesh = if let Some(mesh) = self.hit(chunk, region, &tiles) {
                mesh
            } else {
                reused = false;
                let mesh = Arc::new(contour_region_bounded(
                    &views,
                    dims,
                    level,
                    epoch,
                    region,
                    MAX_CONTOUR_CANDIDATES,
                )?);
                self.insert(chunk, region, tiles, Arc::clone(&mesh));
                mesh
            };
            indices += mesh.indices.len();
            if indices > MAX_DRAW_INDICES {
                return None;
            }
            if !mesh.indices.is_empty() {
                result.push(mesh);
            }
        }
        Some((result, reused))
    }

    fn hit(&mut self, key: Chunk, region: Aabb, tiles: &[(TileId, u64)]) -> Option<Arc<SurfaceMesh>> {
        let chunk =
            self.chunks.get_mut(&key).filter(|chunk| chunk.region == region && chunk.tiles == tiles)?;
        self.oldest.remove(&(chunk.used, key));
        self.tick += 1;
        chunk.used = self.tick;
        self.oldest.insert((self.tick, key));
        Some(Arc::clone(&chunk.mesh))
    }

    fn insert(&mut self, key: Chunk, region: Aabb, tiles: Vec<(TileId, u64)>, mesh: Arc<SurfaceMesh>) {
        if let Some(prior) = self.chunks.remove(&key) {
            self.oldest.remove(&(prior.used, key));
            self.bytes -= prior.bytes;
        }
        let bytes = (mesh.positions.capacity() + mesh.normals.capacity()) * size_of::<[f32; 3]>()
            + mesh.tags.capacity()
            + mesh.material.capacity()
            + mesh.indices.capacity() * size_of::<u32>()
            + tiles.capacity() * size_of::<(TileId, u64)>()
            + 160;
        if bytes > MAX_CACHED_BYTES {
            return;
        }
        while self.bytes + bytes > MAX_CACHED_BYTES {
            let Some((_, oldest)) = self.oldest.pop_first() else { break };
            if let Some(evicted) = self.chunks.remove(&oldest) {
                self.bytes -= evicted.bytes;
            }
        }
        self.tick += 1;
        self.bytes += bytes;
        self.oldest.insert((self.tick, key));
        self.chunks.insert(key, CachedChunk { region, tiles, mesh, used: self.tick, bytes });
    }
}

fn tile_bounds(dims: &LatticeDims, id: TileId) -> Aabb {
    let (a, b) = id.axis.plane_axes();
    let thickness = dims.cell_side();
    let edge = f64::from(tile_edge(id.level)) * dims.pitch_at(id.level);
    let mut origin = dims.origin;
    let mut size = DVec3::ZERO;
    origin[a.component()] += f64::from(id.u) * edge;
    origin[b.component()] += f64::from(id.v) * edge;
    origin[id.axis.component()] += f64::from(id.w) * thickness;
    size[a.component()] = edge;
    size[b.component()] = edge;
    size[id.axis.component()] = thickness;
    Aabb { min: origin, max: origin + size }
}
