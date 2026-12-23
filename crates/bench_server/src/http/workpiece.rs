//! Workpieces (spec 06 6.14 and 6.15, M3 subset): create, list, describe, delete, reset, stats, tiles, tile
//! heightfields, the change journal, exports and the memory estimate. Descriptions come from the published
//! snapshot; tiles are copied out of the simulator's shared-memory store (`tiles.rs`); edits are simulator
//! commands. M3 runs one workpiece per session.
use super::error::ApiError;
use super::session::{run, run_within, session, SessionHandle, COMMAND_TIMEOUT};
use super::stock_upload::stock_request;
use super::Shared;
use crate::tiles::TileLookup;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_types::api::ListPage;
use bench_types::resolution::{ResolutionMode, ResolutionPolicy};
use bench_types::snapshot::{ControlCommand, Snapshot};
use bench_types::workpiece::{
    TileList, WorkpieceCreate, WorkpieceEstimate, WorkpieceJournal, WorkpiecePatch, WorkpieceSummary,
};
use bench_workpiece::lattice::LatticeDims;
use bench_workpiece::resolution::geometry::{cell_of_tile, COARSEST_LEVEL, FINEST_LEVEL};
use bench_workpiece::resolution::precision::MIN_PRECISION_LEVEL;
use bench_workpiece::shm::record::{decode_header, decode_record, encode_empty_record, to_f16_wire};
use bench_workpiece::shm::store_reader::StorePublication;
use bench_workpiece::shm::surface::{build_heightfield, HeightfieldRegion};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::tile_edge;
use bench_workpiece::{Axis, TileId, WorkpieceError};
use glam::DVec3;
use serde::Deserialize;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
mod part;
pub(super) use part::tile_read_error;
use part::{available_memory, full_mode_gate, tile_busy, write_export};
pub use part::{
    dose_layer, estimate, estimate_for, export, heightfield, journal, plotter_layer, tile, DoseQuery,
    ExportQuery, JournalQuery, PlotterQuery,
};

/// Media type of `SBTL` tile records.
pub const TILE_MEDIA_TYPE: &str = "application/vnd.smoothie-bench.tile";
/// Media type of `SBHF` heightfields.
pub const HEIGHTFIELD_MEDIA_TYPE: &str = "application/vnd.smoothie-bench.heightfield";

fn not_found(id: &str) -> ApiError {
    ApiError::not_found("workpiece_not_found", format!("no workpiece {id:?} in this session"))
}

/// The session's workpiece `wid` from the latest snapshot.
pub(super) fn summary(handle: &SessionHandle, wid: &str) -> Result<WorkpieceSummary, ApiError> {
    handle.latest().and_then(|s| s.workpiece.clone()).filter(|w| w.id == wid).ok_or_else(|| not_found(wid))
}

/// Waits until a snapshot shows the workpiece `wid` at an epoch other than `before` (or gone when `gone`).
async fn settled(handle: &SessionHandle, wid: &str, before: Option<u32>) -> Option<WorkpieceSummary> {
    let mut snapshots = handle.snapshots.clone();
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    loop {
        let current = snapshots.borrow_and_update().as_ref().and_then(|s| s.workpiece.clone());
        if let Some(w) = current.filter(|w| w.id == wid && Some(w.epoch) != before) {
            return Some(w);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !matches!(tokio::time::timeout(left, snapshots.changed()).await, Ok(Ok(()))) {
            return None;
        }
    }
}

/// `POST /sessions/{id}/workpieces`: 201 with the description once the simulator published it.
pub async fn create(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Request,
) -> Result<(StatusCode, Json<WorkpieceSummary>), ApiError> {
    let handle = session(&state, &id)?;
    let request =
        stock_request(body, Some(&state.config.data_dir), state.config.settings.default_pitch_mm()).await?;
    full_mode_gate(&handle, &request, available_memory())?;
    let before =
        handle.latest().and_then(|s| s.workpiece.clone()).filter(|w| w.id == request.id).map(|w| w.epoch);
    let json = serde_json::to_string(&request).map_err(|e| ApiError::internal(e.to_string()))?;
    run_within(&handle, ControlCommand::CreateWorkpiece(json), CREATE_TIMEOUT).await?;
    let created = settled(&handle, &request.id, before).await.ok_or_else(|| {
        ApiError::simulator_unavailable("the workpiece was created but no snapshot described it in time")
    })?;
    super::workshop_poses::put_back(&state, &created.id, false).await;
    super::workshop_holds::report(&state, Some(&created.id)).await;
    Ok((StatusCode::CREATED, Json(created)))
}

/// Query naming the live session a workshop part is saved from or put back into.
#[derive(Debug, Deserialize)]
pub struct PartQuery {
    /// The session id.
    pub session: String,
    /// Keep only: the workpiece to save when it is not `wk_<item>` (a build plate whose print becomes an item).
    #[serde(default)]
    from: Option<String>,
}

/// Where a restored part is put: a saved shape holds no placement, that belongs to the machine it goes on.
#[derive(Debug, Deserialize)]
pub struct PartPlacement {
    /// The stock's minimum corner in the part frame, mm.
    pub origin_in_machine_mm: [f64; 3],
    /// Material to report for the saved stock (the file keeps the real one).
    #[serde(default)]
    material: Option<String>,
    /// Restore only a shape saved since it was last loaded: for a part the session already holds from a
    /// recovered run, which anything older must not replace.
    #[serde(default)]
    newer_only: bool,
}

/// The saved shape a restore should load, and whether it was saved since the last load. Loaded shapes are
/// kept aside as `<item>.loaded-<time>.sbwp`.
fn saved_shape(saved: &std::path::Path, newer_only: bool) -> Option<(std::path::PathBuf, bool)> {
    if saved.is_file() {
        return Some((saved.to_path_buf(), true));
    }
    if newer_only {
        return None;
    }
    let prefix = format!("{}.loaded-", saved.file_stem()?.to_str()?);
    std::fs::read_dir(saved.parent()?)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix)))
        .max()
        .map(|path| (path, false))
}

/// Where a copy of `saved` goes when it is loaded now; later times sort later.
fn loaded_copy(saved: &std::path::Path) -> std::path::PathBuf {
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    saved.with_extension(format!("loaded-{nanos:024}.sbwp"))
}

/// The box around a workpiece's material.
#[derive(Debug, serde::Serialize)]
pub struct MaterialBounds {
    min_mm: [f64; 3],
    max_mm: [f64; 3],
}

/// Bounds of the vertices of a binary STL; `None` without triangles.
fn stl_bounds(bytes: &[u8]) -> Option<MaterialBounds> {
    let mut min_mm = [f64::INFINITY; 3];
    let mut max_mm = [f64::NEG_INFINITY; 3];
    // 80 header bytes and a count, then 50 bytes a triangle: normal, three vertices, attribute.
    for triangle in bytes.get(84..)?.chunks_exact(50) {
        for (index, value) in triangle[12..48].chunks_exact(4).enumerate() {
            let value = f64::from(f32::from_le_bytes([value[0], value[1], value[2], value[3]]));
            let axis = index % 3;
            min_mm[axis] = min_mm[axis].min(value);
            max_mm[axis] = max_mm[axis].max(value);
        }
    }
    min_mm[0].is_finite().then_some(MaterialBounds { min_mm, max_mm })
}

/// `GET /sessions/{id}/workpieces/{wid}/material_bounds`: 204 when the workpiece holds no material.
pub async fn material_bounds(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let written = write_export(&state, &handle, &id, &wid, "stl", "stl", None).await?;
    let bytes =
        std::fs::read(&written).map_err(|e| ApiError::internal(format!("{}: {e}", written.display())))?;
    let _ = std::fs::remove_file(&written);
    Ok(stl_bounds(&bytes)
        .map_or_else(|| StatusCode::NO_CONTENT.into_response(), |bounds| Json(bounds).into_response()))
}

/// Where the saved shape of a workshop item lives. Ids are restricted so they cannot leave the folder.
fn part_file(state: &Shared, workshop: &str, item: &str) -> Result<std::path::PathBuf, ApiError> {
    let plain =
        |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !plain(workshop) || !plain(item) {
        return Err(ApiError::validation("/", "invalid_id", "ids hold letters, digits, - and _ only"));
    }
    Ok(state.config.data_dir.join("workshop_parts").join(workshop).join(format!("{item}.sbwp")))
}

/// `POST /workshops/{id}/parts/{item}/keep?session=`: saves the item's workpiece (`wk_<item>`) losslessly, so
/// that taking a part off a machine or switching it off never loses its shape (plan 20 section 20.6).
pub async fn keep_part(
    State(state): State<Shared>,
    Path((workshop, item)): Path<(String, String)>,
    Query(query): Query<PartQuery>,
) -> Result<StatusCode, ApiError> {
    let target = part_file(&state, &workshop, &item)?;
    let handle = session(&state, &query.session)?;
    let wid = query.from.clone().unwrap_or_else(|| format!("wk_{item}"));
    summary(&handle, &wid)?;
    let written = write_export(&state, &handle, &query.session, &wid, "sbwp", "sbwp", None).await?;
    let failed = |e: std::io::Error| ApiError::internal(format!("{}: {e}", target.display()));
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::rename(&written, &target).map_err(failed)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Saves each session's workpiece as an `.sbwp` file for `--save-workpiece-on-exit PATH` (spec 01 section 1.12).
///
/// One workpiece goes to `path` itself; with several, each goes to `path` with `-<session>-<workpiece>`
/// added before the extension. Returns the files written and the problems, one line each.
pub async fn save_on_exit(state: &Shared, path: &std::path::Path) -> (Vec<std::path::PathBuf>, Vec<String>) {
    let mut found = Vec::new();
    for handle in state.sessions.list() {
        if let Some(workpiece) = handle.latest().and_then(|snapshot| snapshot.workpiece.clone()) {
            found.push((handle, workpiece.id));
        }
    }
    let (mut written, mut problems) = (Vec::new(), Vec::new());
    let several = found.len() > 1;
    for (handle, wid) in &found {
        let target = if several {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let extension = path.extension().map_or("sbwp".into(), |e| e.to_string_lossy().into_owned());
            path.with_file_name(format!("{stem}-{}-{wid}.{extension}", handle.id))
        } else {
            path.to_path_buf()
        };
        let result = async {
            let exported = write_export(state, handle, &handle.id, wid, "sbwp", "sbwp", None)
                .await
                .map_err(|e| format!("{}: {}", e.code, e.message))?;
            let copied = std::fs::copy(&exported, &target).map_err(|e| format!("{}: {e}", target.display()));
            let _ = std::fs::remove_file(&exported);
            copied.map(|_| ())
        }
        .await;
        match result {
            Ok(()) => written.push(target),
            Err(error) => problems.push(format!("workpiece {wid} of session {}: {error}", handle.id)),
        }
    }
    (written, problems)
}

/// `POST /workshops/{id}/parts/{item}/restore?session=`: puts a saved shape back as `wk_<item>`. Answers 204
/// when the item has no saved shape (the normal case for fresh stock, so not an error).
pub async fn restore_part(
    State(state): State<Shared>,
    Path((workshop, item)): Path<(String, String)>,
    Query(query): Query<PartQuery>,
    Json(placement): Json<PartPlacement>,
) -> Result<Response, ApiError> {
    let target = part_file(&state, &workshop, &item)?;
    let Some((saved, is_new)) = saved_shape(&target, placement.newer_only) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let handle = session(&state, &query.session)?;
    let failed = |e: std::io::Error| ApiError::internal(format!("{}: {e}", saved.display()));
    // The session's journal names the file it loaded, so that file must never be overwritten by a later save.
    let source = if is_new {
        let copy = loaded_copy(&target);
        std::fs::copy(&saved, &copy).map_err(failed)?;
        copy
    } else {
        saved.clone()
    };
    let bytes = std::fs::read(&source).map_err(failed)?;
    let dims = bench_workpiece::sbwp::inspect_sbwp(&bytes)
        .map_err(|e| ApiError::internal(format!("{}: {e}", saved.display())))?;
    let wid = format!("wk_{item}");
    let file = std::path::absolute(&source).map_err(|e| ApiError::internal(e.to_string()))?;
    let shape = bench_types::workpiece::StockShape::FromSbwp {
        file: file.to_string_lossy().into_owned(),
        size_mm: dims.extent.to_array(),
    };
    let mut request: bench_types::workpiece::WorkpieceCreate = serde_json::from_value(
        serde_json::json!({ "id": wid, "shape": serde_json::to_value(shape).map_err(|e| ApiError::internal(e.to_string()))? }),
    )
    .map_err(|e| ApiError::internal(e.to_string()))?;
    request.pitch_mm = dims.pitch;
    request.origin_in_machine_mm = placement.origin_in_machine_mm;
    if let Some(material) = placement.material {
        request.material = material;
    }
    let before =
        handle.latest().and_then(|s| s.workpiece.clone()).filter(|w| w.id == request.id).map(|w| w.epoch);
    let json = serde_json::to_string(&request).map_err(|e| ApiError::internal(e.to_string()))?;
    run_within(&handle, ControlCommand::CreateWorkpiece(json), CREATE_TIMEOUT).await?;
    let created = settled(&handle, &request.id, before).await.ok_or_else(|| {
        ApiError::simulator_unavailable("the saved part was restored but no snapshot described it in time")
    })?;
    if is_new {
        std::fs::remove_file(&target).map_err(failed)?;
    }
    super::workshop_poses::put_back(&state, &created.id, true).await;
    super::workshop_holds::report(&state, Some(&created.id)).await;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

/// `GET /sessions/{id}/workpieces`.
pub async fn list(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<ListPage<WorkpieceSummary>>, ApiError> {
    let handle = session(&state, &id)?;
    let items = handle.latest().and_then(|s| s.workpiece.clone()).into_iter().collect();
    Ok(Json(ListPage { items, next_cursor: None }))
}

/// `GET /sessions/{id}/workpieces/{wid}`.
pub async fn get(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<Json<WorkpieceSummary>, ApiError> {
    Ok(Json(summary(&session(&state, &id)?, &wid)?))
}

/// `DELETE /sessions/{id}/workpieces/{wid}`: 204.
pub async fn delete(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    run(&handle, ControlCommand::DeleteWorkpiece { id: wid }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/{id}/workpieces/{wid}/reset`: the description at the new epoch.
pub async fn reset(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<Json<WorkpieceSummary>, ApiError> {
    let handle = session(&state, &id)?;
    let before = summary(&handle, &wid)?.epoch;
    run(&handle, ControlCommand::ResetWorkpiece { id: wid.clone() }).await?;
    let after = settled(&handle, &wid, Some(before))
        .await
        .ok_or_else(|| ApiError::simulator_unavailable("the reset was accepted but not published in time"))?;
    Ok(Json(after))
}

/// Materializing the full stock or a saved part can outlast the ordinary command deadline.
const CREATE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);
/// Writing a part to disk grows with the part and with how busy the machine is; the ordinary command limit
/// would answer `503 simulator_stalled` while the simulator is still writing.
const EXPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);
/// Finding the connected piece walks the whole part, which takes longer than an ordinary command.
const REMOVE_BODY_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);

/// Body of `POST /sessions/{id}/workpieces/{wid}/remove_body`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveBody {
    /// A point inside the body, in the workpiece frame, mm.
    seed_mm: [f64; 3],
}

/// `POST /sessions/{id}/workpieces/{wid}/remove_body`: takes a loose piece out; 204.
pub async fn remove_body(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Json(body): Json<RemoveBody>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let command = ControlCommand::RemoveBody { id: wid, seed_mm: body.seed_mm };
    run_within(&handle, command, REMOVE_BODY_TIMEOUT).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /sessions/{id}/workpieces/{wid}`: the changed description.
#[allow(clippy::float_cmp)] // the published value is a copy of the requested one
pub async fn patch(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Json(request): Json<WorkpiecePatch>,
) -> Result<Json<WorkpieceSummary>, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let json = serde_json::to_string(&request).map_err(|e| ApiError::internal(e.to_string()))?;
    run(&handle, ControlCommand::UpdateWorkpiece { id: wid.clone(), patch: json }).await?;
    let is_published = |w: &WorkpieceSummary| {
        w.id == wid
            && request.name.as_ref().is_none_or(|name| *name == w.name)
            && request.origin_in_machine_mm.is_none_or(|origin| origin == w.origin_in_machine_mm)
    };
    let mut snapshots = handle.snapshots.clone();
    let published = tokio::time::timeout(COMMAND_TIMEOUT, async {
        loop {
            let current = snapshots.borrow_and_update().as_ref().and_then(|s| s.workpiece.clone());
            if let Some(w) = current.filter(|w| is_published(w)) {
                return Some(w);
            }
            snapshots.changed().await.ok()?;
        }
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| ApiError::simulator_unavailable("the change was accepted but not published in time"))?;
    Ok(Json(published))
}

/// `GET /sessions/{id}/workpieces/{wid}/stats`.
pub async fn stats(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let handle = session(&state, &id)?;
    let workpiece = summary(&handle, &wid)?;
    let mut stats = handle.tiles.stats();
    stats["workpiece"] = serde_json::to_value(&workpiece).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(stats))
}

/// Query of `GET .../tiles`.
#[derive(Debug, Deserialize)]
pub struct TilesQuery {
    /// `x`, `y` or `z` (default every set).
    pub axis: Option<String>,
}

fn parse_axis(text: &str) -> Result<Axis, ApiError> {
    match text {
        "x" => Ok(Axis::X),
        "y" => Ok(Axis::Y),
        "z" => Ok(Axis::Z),
        _ => Err(ApiError::validation("/axis", "invalid_axis", format!("axis {text:?} is not x, y or z"))),
    }
}

pub(super) fn no_store() -> ApiError {
    ApiError::simulator_unavailable("the simulator has not published its tile store")
}

/// `GET /sessions/{id}/workpieces/{wid}/tiles?axis=z`.
pub async fn tiles(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<TilesQuery>,
) -> Result<Json<TileList>, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let axis = query.axis.as_deref().map(parse_axis).transpose()?;
    handle
        .tiles
        .list(axis)
        .map_err(|error| tile_read_error(error, ApiError::simulator_unavailable))?
        .map(Json)
        .ok_or_else(no_store)
}

/// Path of one tile: `{axis}/{level}/{u}/{v}/{w}`.
pub(super) type TilePath = (String, String, String, i8, i32, i32, i32);

pub(super) fn tile_id((_, _, axis, level, u, v, w): &TilePath) -> Result<TileId, ApiError> {
    Ok(TileId { axis: parse_axis(axis)?, level: *level, u: *u, v: *v, w: *w })
}

fn absent_tile(
    snapshot: &Snapshot,
    workpiece: &WorkpieceSummary,
    id: TileId,
    publication: StorePublication,
) -> Result<Vec<u8>, ApiError> {
    if publication.store_id as u32 != snapshot.generation
        || publication.epoch != workpiece.epoch
        || publication.version != workpiece.version
    {
        return Err(tile_busy(
            "the shared tile directory and simulator snapshot describe different workpiece versions",
        ));
    }
    let missing = || ApiError::not_found("tile_not_found", format!("tile {id} is not published"));
    if id.level > COARSEST_LEVEL {
        return Err(missing());
    }
    let dims = LatticeDims::new(
        DVec3::from_array(workpiece.bounds_min_mm),
        DVec3::from_array(workpiece.bounds_max_mm),
        workpiece.full_pitch_mm,
    )
    .map_err(|error| ApiError::internal(error.to_string()))?;
    if !dims.contains_tile(&id) {
        return Err(missing());
    }
    let resolution = snapshot
        .resolution
        .as_ref()
        .filter(|resolution| resolution.workpiece_id == workpiece.id)
        .ok_or_else(|| tile_busy("the simulator has not published the current workpiece cell levels"))?;
    if let Some(window) = resolution
        .precision_window
        .as_ref()
        .filter(|window| window.replaced_tiles.binary_search(&id.to_string()).is_ok())
    {
        return Err(missing().with_details(json!({ "precision_level": window.level })));
    }
    let cell = cell_of_tile(&id);
    let cell_level = resolution
        .cells
        .binary_search_by_key(&cell, |entry| entry.cell)
        .map_or(resolution.default_level, |i| resolution.cells[i].level);
    if cell_level != id.level {
        return Err(missing().with_details(json!({"cell_level": cell_level})));
    }
    if id.level < FINEST_LEVEL {
        // A cell-wide level cannot confirm coverage of a sparse precision window.
        return Err(tile_busy("the simulator has not published precision-window tile coverage"));
    }
    Ok(encode_empty_record(&dims, id, publication.epoch, publication.version))
}

/// The record of `path`, or a 304 when `If-None-Match` names its current entity tag.
fn tile_response(
    state: &Shared,
    path: &TilePath,
    headers: &HeaderMap,
    media_type: &'static str,
    variant: &'static str,
    body: impl FnOnce(Vec<u8>, u32) -> Result<Vec<u8>, ApiError>,
) -> Result<Response, ApiError> {
    let handle = session(state, &path.0)?;
    let snapshot = handle.latest().ok_or_else(|| not_found(&path.1))?;
    let workpiece =
        snapshot.workpiece.as_ref().filter(|w| w.id == path.1).ok_or_else(|| not_found(&path.1))?;
    let id = tile_id(path)?;
    let lookup = handle.tiles.record(&id).map_err(|error| tile_read_error(error, ApiError::internal))?;
    let (version, bytes, epoch) = match lookup {
        TileLookup::NoStore => return Err(no_store()),
        TileLookup::Published(info, bytes, epoch) => (info.version, bytes, epoch),
        TileLookup::Absent(publication) => {
            (publication.version, absent_tile(&snapshot, workpiece, id, publication)?, publication.epoch)
        }
        TileLookup::PublicationChanged => {
            return Err(tile_busy("the shared tile directory is being published"))
        }
    };
    let record = decode_header(&bytes).map_err(|error| ApiError::internal(error.to_string()))?;
    if record.id != id || record.version != version || record.epoch != epoch || epoch != workpiece.epoch {
        return Err(ApiError::simulator_unavailable("tile record does not match the current workpiece"));
    }
    let etag = format!(r#""e{epoch}-v{version}-l{}{variant}""#, id.level);
    let tag = HeaderValue::from_str(&etag).map_err(|error| ApiError::internal(error.to_string()))?;
    let cache = (header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    let vary = (header::VARY, HeaderValue::from_static("Accept"));
    let mut response = if let Some(tag) = super::compression::cached_tag(headers, &tag) {
        (StatusCode::NOT_MODIFIED, [(header::ETAG, tag), cache, vary]).into_response()
    } else {
        let payload = body(bytes, epoch)?;
        (
            [(header::CONTENT_TYPE, HeaderValue::from_static(media_type)), (header::ETAG, tag), cache, vary],
            payload,
        )
            .into_response()
    };
    response.extensions_mut().insert(super::compression::Revalidatable);
    Ok(response)
}

#[derive(Default)]
struct TileAccept {
    f16: bool,
    max_bytes: Option<usize>,
}

static EXPORTS: AtomicU64 = AtomicU64::new(0);

/// Bytes per ray assumed by the estimate: one interval (two `f32`, material, flags) plus its share of the
/// tile tables; uniform tiles are far cheaper, so this is an upper bound for simple stock.
const BYTES_PER_RAY: u64 = 16;

#[cfg(test)]
mod saved_shape_tests {
    #[test]
    fn a_shape_saved_since_the_last_load_wins_and_loaded_ones_remain_as_a_fallback() {
        let folder = tempfile::tempdir().expect("folder");
        let target = folder.path().join("item_5.sbwp");
        assert_eq!(super::saved_shape(&target, false), None);
        std::fs::write(&target, b"first").expect("save");
        assert_eq!(super::saved_shape(&target, true), Some((target.clone(), true)));
        let older = super::loaded_copy(&target);
        std::fs::rename(&target, &older).expect("load");
        std::fs::write(folder.path().join("item_50.loaded-999999999999999999999999.sbwp"), b"other")
            .expect("other");
        assert_eq!(super::saved_shape(&target, true), None, "nothing new to replace a recovered part with");
        assert_eq!(super::saved_shape(&target, false), Some((older, false)));
    }
}
