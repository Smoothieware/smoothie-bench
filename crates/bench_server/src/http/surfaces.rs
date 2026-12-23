//! HTTP extraction of three-dimensional surfaces from the simulator's shared tile store.
use super::error::ApiError;
use super::session::{session, SessionHandle};
use super::workpiece::{no_store, summary, tile_id, tile_read_error, TilePath, HEIGHTFIELD_MEDIA_TYPE};
use super::Shared;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bench_types::workpiece::WorkpieceSummary;
use bench_workpiece::lattice::LatticeDims;
use bench_workpiece::resolution::geometry::{COARSEST_LEVEL, FINEST_LEVEL};
use bench_workpiece::resolution::precision::MIN_PRECISION_LEVEL;
use bench_workpiece::shm::contour::{contour_region, contour_region_bounded};
use bench_workpiece::shm::record::{decode_record, TileRecord};
use bench_workpiece::shm::surface::{build_heightfield, HeightfieldRegion};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{tile_edge, Aabb};
use bench_workpiece::{Axis, TileId};
use glam::DVec3;
use serde::Deserialize;
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

const MESH_MEDIA_TYPE: &str = "application/vnd.smoothie-bench.mesh";
const MAX_TRIANGLES: usize = 500_000;
const MAX_FINE_CANDIDATES: usize = 250_000;
const CACHE_BYTES: usize = 256 * 1024 * 1024;

#[derive(PartialEq)]
struct MeshKey {
    turning: bool,
    session: String,
    workpiece: String,
    store_id: u64,
    epoch: u32,
    bounds: [u64; 6],
    level: i8,
    budget: usize,
    versions: Vec<(TileId, u64)>,
}

type CachedMesh = (MeshKey, axum::body::Bytes, String);

pub(super) struct SurfaceJobs {
    workers: Arc<Semaphore>,
    cache: Mutex<VecDeque<CachedMesh>>,
}

impl Default for SurfaceJobs {
    fn default() -> Self {
        Self { workers: Arc::new(Semaphore::new(2)), cache: Mutex::default() }
    }
}

impl SurfaceJobs {
    fn cached(&self, key: &MeshKey) -> Option<(axum::body::Bytes, String)> {
        let mut cache = self.cache.lock().ok()?;
        let index = cache.iter().position(|(entry, _, _)| entry == key)?;
        let entry = cache.remove(index)?;
        let result = (entry.1.clone(), entry.2.clone());
        cache.push_back(entry);
        Some(result)
    }

    fn insert(&self, key: MeshKey, bytes: axum::body::Bytes, tag: String) {
        let Ok(mut cache) = self.cache.lock() else { return };
        let mut size = cache.iter().map(|(key, bytes, _)| cache_size(key, bytes.len())).sum::<usize>();
        let added = cache_size(&key, bytes.len());
        if added > CACHE_BYTES {
            return;
        }
        while size + added > CACHE_BYTES || cache.len() >= 512 {
            let Some((old_key, old_bytes, _)) = cache.pop_front() else { break };
            size -= cache_size(&old_key, old_bytes.len());
        }
        cache.push_back((key, bytes, tag));
    }
}

fn cache_size(key: &MeshKey, payload: usize) -> usize {
    payload + key.versions.len() * std::mem::size_of::<(TileId, u64)>()
}

#[derive(Debug, Deserialize)]
pub(super) struct MeshQuery {
    #[serde(default)]
    turning: bool,
    region: String,
    max_triangles: Option<usize>,
}

struct Extraction {
    turning: bool,
    handle: SessionHandle,
    summary: WorkpieceSummary,
    dims: LatticeDims,
    region: Aabb,
    level: Option<i8>,
    required_tile: Option<TileId>,
    budget: usize,
}

fn geometry(summary: &WorkpieceSummary) -> Result<LatticeDims, ApiError> {
    LatticeDims::new(
        DVec3::from_array(summary.bounds_min_mm),
        DVec3::from_array(summary.bounds_max_mm),
        summary.full_pitch_mm,
    )
    .map_err(|error| ApiError::internal(error.to_string()))
}

fn parse_region(value: &str) -> Result<Aabb, ApiError> {
    let invalid = || {
        ApiError::validation(
            "/region",
            "invalid_region",
            "expected six finite coordinates in increasing bounds",
        )
    };
    let coordinates: Vec<f64> =
        value.split(',').map(str::parse).collect::<Result<_, _>>().map_err(|_| invalid())?;
    let [x0, y0, z0, x1, y1, z1]: [f64; 6] = coordinates.try_into().map_err(|_| invalid())?;
    let min = DVec3::new(x0, y0, z0);
    let max = DVec3::new(x1, y1, z1);
    if !min.is_finite() || !max.is_finite() || !min.cmplt(max).all() {
        return Err(invalid());
    }
    Ok(Aabb { min, max })
}

#[derive(Debug, Deserialize)]
pub(super) struct HeightfieldQuery {
    region: String,
    level: Option<i8>,
}

pub(super) async fn region_heightfield(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<HeightfieldQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let summary = summary(&handle, &wid)?;
    let dims = geometry(&summary)?;
    let invalid = || {
        ApiError::validation(
            "/region",
            "invalid_region",
            "expected four finite coordinates in increasing bounds",
        )
    };
    let mut values = query.region.split(',');
    let mut coordinate = || {
        values
            .next()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(invalid)
    };
    let [x0, y0, x1, y1] = [coordinate()?, coordinate()?, coordinate()?, coordinate()?];
    if values.next().is_some() || x0 >= x1 || y0 >= y1 {
        return Err(invalid());
    }
    if query.level.is_some_and(|level| !(MIN_PRECISION_LEVEL..=COARSEST_LEVEL).contains(&level)) {
        return Err(ApiError::validation(
            "/level",
            "invalid_level",
            "heightfield level is outside the supported range",
        ));
    }
    let region = Aabb {
        min: DVec3::new(x0, y0, dims.origin.z),
        max: DVec3::new(x1, y1, dims.origin.z + dims.extent.z),
    };
    let permit = worker(&state).await?;
    let (body, tag) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let (_, epoch, tiles) = handle
            .tiles
            .snapshot_records(
                |id| id.axis == Axis::Z && tile_bounds(id, &dims).intersects(&region),
                CACHE_BYTES as u64,
            )
            .map_err(|error| tile_read_error(error, ApiError::simulator_unavailable))?
            .ok_or_else(no_store)?;
        if epoch != summary.epoch {
            return Err(ApiError::simulator_unavailable(
                "the workpiece epoch changed during heightfield extraction",
            ));
        }
        let level = query.level.unwrap_or_else(|| tiles.iter().map(|(id, _, _)| id.level).max().unwrap_or(0));
        let rect = dims.rays_in_rect(Axis::Z, level, (x0, y0), (x1, y1)).ok_or_else(invalid)?;
        let width = rect.a1 - rect.a0 + 1;
        let height = rect.b1 - rect.b0 + 1;
        if u64::from(width) * u64::from(height) > 4_000_000 {
            return Err(ApiError::validation(
                "/region",
                "heightfield_too_large",
                "request a smaller region or a coarser level",
            ));
        }
        let region = HeightfieldRegion {
            a0: rect.a0,
            b0: rect.b0,
            width,
            height,
            level,
            pitch_mm: dims.pitch_at(level),
            origin: dims.origin.to_array(),
        };
        let records = decode_tiles(tiles, epoch)?;
        let views: Vec<&dyn TileView> = records.iter().map(|tile| tile as &dyn TileView).collect();
        let field = build_heightfield(&views, &region, epoch);
        let body = axum::body::Bytes::from(field.encode());
        let tag = entity_tag(&body, epoch, field.version, level);
        Ok::<_, ApiError>((body, tag))
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))??;
    Ok(binary_response(&headers, HEIGHTFIELD_MEDIA_TYPE, body, &tag))
}

pub(super) async fn region_mesh(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<MeshQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let summary = summary(&handle, &wid)?;
    let dims = geometry(&summary)?;
    let budget = query.max_triangles.unwrap_or(MAX_TRIANGLES);
    if !(1..=MAX_TRIANGLES).contains(&budget) {
        return Err(ApiError::validation(
            "/max_triangles",
            "invalid_limit",
            "triangle limit must be 1 to 500000",
        ));
    }
    let region = parse_region(&query.region)?;
    respond(
        state,
        Extraction { turning: query.turning, handle, summary, dims, region, level: None, required_tile: None, budget },
        headers,
    )
    .await
}

pub(super) async fn tile_mesh(
    State(state): State<Shared>,
    Path(path): Path<TilePath>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let tile = tile_id(&path)?;
    if tile.axis != Axis::Z || !(MIN_PRECISION_LEVEL..=COARSEST_LEVEL).contains(&tile.level) {
        return Err(ApiError::validation("/tile", "unsupported", "expected a Z tile at a supported level"));
    }
    let handle = session(&state, &path.0)?;
    let summary = summary(&handle, &path.1)?;
    let dims = geometry(&summary)?;
    if !dims.contains_tile(&tile) {
        return Err(ApiError::not_found("tile_not_found", format!("tile {tile} is outside the workpiece")));
    }
    let pitch = dims.pitch_at(tile.level);
    let side = pitch * f64::from(tile_edge(tile.level));
    let mut min = dims.origin + DVec3::new(f64::from(tile.u) * side, f64::from(tile.v) * side, 0.0);
    let max = min + DVec3::new(side, side, dims.extent.z + pitch);
    // The exterior cap is owned by the first footprint, even if its crossing is just outside the lattice.
    if tile.u == 0 {
        min.x -= pitch;
    }
    if tile.v == 0 {
        min.y -= pitch;
    }
    min.z -= pitch;
    let region = Aabb { min, max };
    respond(
        state,
        Extraction {
            turning: false,
            handle,
            summary,
            dims,
            region,
            level: Some(tile.level),
            required_tile: (tile.level < FINEST_LEVEL).then_some(tile),
            budget: MAX_TRIANGLES,
        },
        headers,
    )
    .await
}

async fn respond(state: Shared, input: Extraction, headers: HeaderMap) -> Result<Response, ApiError> {
    let permit = worker(&state).await?;
    let (body, tag) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        extract(&state.surfaces, input)
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))??;
    Ok(binary_response(&headers, MESH_MEDIA_TYPE, body, &tag))
}

async fn worker(state: &Shared) -> Result<tokio::sync::OwnedSemaphorePermit, ApiError> {
    state
        .surfaces
        .workers
        .clone()
        .acquire_owned()
        .await
        .map_err(|error| ApiError::internal(error.to_string()))
}

fn binary_response(
    headers: &HeaderMap,
    media_type: &'static str,
    body: axum::body::Bytes,
    tag: &str,
) -> Response {
    let cache = (header::CACHE_CONTROL, "no-cache");
    let tag = HeaderValue::from_str(tag).expect("entity_tag generates an ASCII header");
    let mut response = if let Some(tag) = super::compression::cached_tag(headers, &tag) {
        (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)], [cache]).into_response()
    } else {
        ([(header::CONTENT_TYPE, media_type), cache], [(header::ETAG, tag)], body).into_response()
    };
    response.extensions_mut().insert(super::compression::Revalidatable);
    response
}

fn entity_tag(body: &[u8], epoch: u32, version: u64, level: i8) -> String {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    format!(r#""e{epoch}-v{version}-l{level}-{:016x}""#, hasher.finish())
}

fn extract(jobs: &SurfaceJobs, input: Extraction) -> Result<(axum::body::Bytes, String), ApiError> {
    let Extraction { turning, handle, summary, dims, region, level, required_tile, budget } = input;
    let halo = DVec3::splat(3.0 * dims.pitch_at(level.filter(|level| *level >= 0).unwrap_or(COARSEST_LEVEL)));
    let neighborhood = Aabb { min: region.min - halo, max: region.max + halo };
    let (store_id, epoch, tiles) = handle
        .tiles
        .snapshot_records(|id| tile_bounds(id, &dims).intersects(&neighborhood), CACHE_BYTES as u64)
        .map_err(|error| tile_read_error(error, ApiError::simulator_unavailable))?
        .ok_or_else(no_store)?;
    if epoch != summary.epoch {
        return Err(ApiError::simulator_unavailable("the workpiece epoch changed during mesh extraction"));
    }
    let versions: Vec<_> = tiles.iter().map(|(id, version, _)| (*id, *version)).collect();
    if let Some(tile) = required_tile.filter(|tile| !versions.iter().any(|(id, _)| id == tile)) {
        return Err(ApiError::not_found("tile_not_found", format!("tile {tile} is not published")));
    }
    let level = level.unwrap_or_else(|| versions.iter().map(|(id, _)| id.level).min().unwrap_or(0));
    let turning = turning && region.min.cmple(dims.origin).all()
        && region.max.cmpge(dims.origin + dims.extent).all();
    let key = MeshKey {
        turning,
        session: handle.id,
        workpiece: summary.id,
        store_id,
        epoch,
        bounds: [region.min.x, region.min.y, region.min.z, region.max.x, region.max.y, region.max.z]
            .map(f64::to_bits),
        level,
        budget,
        versions,
    };
    if let Some(result) = jobs.cached(&key) {
        return Ok(result);
    }
    let records = decode_tiles(tiles, epoch)?;
    let views: Vec<&dyn TileView> = records.iter().map(|tile| tile as &dyn TileView).collect();
    if turning {
        if let Some(mesh) = bench_workpiece::shm::turning::bar_mesh(&views, &dims, epoch, budget) {
            let bytes = axum::body::Bytes::from(mesh.encode());
            let tag = entity_tag(&bytes, epoch, mesh.version, mesh.level);
            jobs.insert(key, bytes.clone(), tag.clone());
            return Ok((bytes, tag));
        }
    }
    let last_level = required_tile.map_or(COARSEST_LEVEL, |tile| tile.level);
    for output_level in level..=last_level {
        let mesh = if turning || output_level < FINEST_LEVEL {
            let Some(mesh) =
                contour_region_bounded(&views, &dims, output_level, epoch, region, MAX_FINE_CANDIDATES)
            else {
                continue;
            };
            mesh
        } else {
            contour_region(&views, &dims, output_level, epoch, region)
        };
        if mesh.indices.len() / 3 <= budget {
            let bytes = axum::body::Bytes::from(mesh.encode());
            let tag = entity_tag(&bytes, epoch, mesh.version, output_level);
            // Retain the originally requested level in the cache key, including rounded-down budgets.
            jobs.insert(key, bytes.clone(), tag.clone());
            return Ok((bytes, tag));
        }
    }
    Err(ApiError::validation(
        "/max_triangles",
        "mesh_too_large",
        "the region exceeds the triangle or extraction limit at the available levels",
    ))
}

fn decode_tiles(tiles: Vec<(TileId, u64, Vec<u8>)>, epoch: u32) -> Result<Vec<TileRecord>, ApiError> {
    tiles
        .into_iter()
        .map(|(id, version, bytes)| {
            let record = decode_record(&bytes).map_err(|error| ApiError::internal(error.to_string()))?;
            if record.header.id != id || record.header.version != version || record.header.epoch != epoch {
                return Err(ApiError::simulator_unavailable(
                    "tile record does not match its directory entry",
                ));
            }
            Ok(record)
        })
        .collect()
}

fn tile_bounds(id: TileId, dims: &LatticeDims) -> Aabb {
    let pitch = dims.pitch_at(id.level);
    let edge = f64::from(tile_edge(id.level)) * pitch;
    let (u, v) = id.axis.plane_axes();
    let (lo, hi) = dims.layer_bounds(id.w);
    let mut min = dims.origin;
    min[u.component()] += f64::from(id.u) * edge;
    min[v.component()] += f64::from(id.v) * edge;
    min[id.axis.component()] += lo;
    let max = min + u.unit() * edge + v.unit() * edge + id.axis.unit() * (hi - lo);
    Aabb { min, max }
}
