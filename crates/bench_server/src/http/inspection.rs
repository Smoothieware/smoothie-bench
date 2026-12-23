//! Read-only machining inspection (plan improve-6): sections, the starting stock, starting-stock comparison
//! and the part-relative motion trace. Coordinates on this API are in the part frame; the simulator works in
//! the stock's own frame, so requests are translated here with the stock origin of the latest snapshot and
//! that origin travels with the query: if the stock moved meanwhile the simulator answers "stale".
use super::error::ApiError;
use super::machine::query_sim;
use super::session::{session, SessionHandle};
use super::workpiece::summary;
use super::Shared;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use bench_types::inspection::{
    InspectionClassification, InspectionClassifyRequest, InspectionSection, PartTracePage, MAX_CLASSIFY_POINTS,
    MAX_TRACE_PAGE,
};
use bench_types::workpiece::WorkpieceSummary;
use bench_wire::ipc::{InspectBaselineReply, InspectQuery, SimQuery};
use bench_workpiece::inspection_wire::{encode_sbib, MeshArrays};
use serde::Deserialize;

/// Points per simulator query: 256 triangles of two samples, so one query stays well below 128 KiB.
const POINTS_PER_QUERY: usize = 512;
/// Media type of the binary geometry body.
pub const SBIB_MEDIA_TYPE: &str = "application/vnd.smoothie-bench.inspection-geometry";

fn nm(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn bad(field: &str, message: impl Into<String>) -> ApiError {
    ApiError::validation(&format!("/{field}"), "invalid_field", message)
}

/// The stock as the caller displays it: same epoch, and the origin the server translates with.
fn identity(handle: &SessionHandle, wid: &str, epoch: Option<u32>) -> Result<WorkpieceSummary, ApiError> {
    let piece = summary(handle, wid)?;
    if epoch.is_some_and(|epoch| epoch != piece.epoch) {
        return Err(stale("the workpiece epoch changed"));
    }
    Ok(piece)
}

fn stale(message: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "inspection_stale", message.to_owned())
}

/// Inspection error codes of the simulator, mapped before the generic session mapping.
async fn ask(handle: &SessionHandle, client: Option<u32>, query: InspectQuery) -> Result<String, ApiError> {
    let request = match client {
        Some(client) => SimQuery::InspectForClient { client, query },
        None => SimQuery::Inspect(query),
    };
    query_sim(handle, request).await.map_err(|error| {
        let message = error.message.clone();
        match error.details.get("simulator_code").and_then(serde_json::Value::as_str) {
            Some("inspection.stale_identity") => stale(&message),
            Some("inspection.baseline_unavailable") => {
                ApiError::new(StatusCode::CONFLICT, "inspection_baseline_unavailable", message)
            }
            Some("inspection.busy") => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "inspection_busy", message),
            _ => error,
        }
    })
}

fn parse<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, ApiError> {
    serde_json::from_str(json).map_err(|e| ApiError::internal(format!("simulator reply: {e}")))
}

fn shift(point: &mut [f64; 3], origin: [f64; 3]) {
    for (value, offset) in point.iter_mut().zip(origin) {
        *value += offset;
    }
}

/// `GET .../inspection/section` query.
#[derive(Debug, Deserialize)]
pub struct SectionQuery {
    /// Plane normal: `x`, `y` or `z`.
    axis: String,
    /// Plane coordinate in the part frame, mm.
    coordinate_mm: f64,
    /// `current` (default) or `baseline`.
    source: Option<String>,
    /// `preview` (default) or `settled`.
    quality: Option<String>,
    /// The epoch the caller displays.
    epoch: Option<u32>,
    /// Scheduling key for the focused workshop client.
    client: Option<u32>,
}

/// `GET /sessions/{id}/workpieces/{wid}/inspection/section`.
pub async fn section(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<SectionQuery>,
) -> Result<Json<InspectionSection>, ApiError> {
    let handle = session(&state, &id)?;
    let piece = identity(&handle, &wid, query.epoch)?;
    let axis: u8 = match query.axis.as_str() {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => return Err(bad("axis", "axis is x, y or z")),
    };
    if !query.coordinate_mm.is_finite() || query.coordinate_mm.abs() > 1e6 {
        return Err(bad("coordinate_mm", "coordinate_mm must be a finite position"));
    }
    let baseline = match query.source.as_deref().unwrap_or("current") {
        "current" => false,
        "baseline" => true,
        _ => return Err(bad("source", "source is current or baseline")),
    };
    let settled = match query.quality.as_deref().unwrap_or("preview") {
        "preview" => false,
        "settled" => true,
        _ => return Err(bad("quality", "quality is preview or settled")),
    };
    let origin = piece.origin_in_machine_mm;
    let request = InspectQuery::Section {
        workpiece: wid,
        epoch: piece.epoch,
        origin_nm: origin.map(nm),
        axis,
        position_nm: nm(query.coordinate_mm - origin[usize::from(axis)]),
        baseline,
        settled,
    };
    let mut reply: InspectionSection = parse(&ask(&handle, query.client, request).await?)?;
    reply.coordinate_mm += origin[usize::from(axis)];
    shift(&mut reply.first_center_mm, origin);
    shift(&mut reply.bounds_min_mm, origin);
    shift(&mut reply.bounds_max_mm, origin);
    Ok(Json(reply))
}

/// `GET .../inspection/baseline` query.
#[derive(Debug, Deserialize)]
pub struct BaselineQuery {
    /// The epoch the caller displays.
    epoch: Option<u32>,
    /// Scheduling key for the focused workshop client.
    client: Option<u32>,
}

/// `GET /sessions/{id}/workpieces/{wid}/inspection/baseline`: the starting stock as `SBIB` geometry in the part
/// frame.
pub async fn baseline(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<BaselineQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let piece = identity(&handle, &wid, query.epoch)?;
    let origin = piece.origin_in_machine_mm;
    let request = InspectQuery::Baseline { workpiece: wid, epoch: piece.epoch, origin_nm: origin.map(nm) };
    let reply: InspectBaselineReply = parse(&ask(&handle, query.client, request).await?)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&reply.arrays_b64)
        .map_err(|e| ApiError::internal(format!("simulator geometry: {e}")))?;
    let (vertices, indices) = (reply.meta.vertex_count as usize, reply.meta.index_count as usize);
    let mut arrays = MeshArrays::decode(&bytes, vertices, indices).map_err(|e| ApiError::internal(e.0))?;
    arrays.translate(origin);
    let meta = serde_json::to_string(&reply.meta).map_err(|e| ApiError::internal(e.to_string()))?;
    let body = encode_sbib(&meta, &arrays).map_err(|e| ApiError::internal(e.0))?;
    Ok(([(header::CONTENT_TYPE, SBIB_MEDIA_TYPE), (header::CACHE_CONTROL, "no-store")], body).into_response())
}

fn op(field: &str, value: &str) -> Result<u64, ApiError> {
    value.parse().map_err(|_| bad(field, format!("{field} is a decimal operation index")))
}

/// `POST /sessions/{id}/workpieces/{wid}/inspection/classification`: starting-stock and current material at
/// part-frame points, against the geometry the caller displays (its reset and newest operation).
pub async fn classification(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(params): Query<BaselineQuery>,
    Json(request): Json<InspectionClassifyRequest>,
) -> Result<Json<InspectionClassification>, ApiError> {
    if request.points.is_empty() || request.points.len() > MAX_CLASSIFY_POINTS {
        return Err(bad("points", format!("between 1 and {MAX_CLASSIFY_POINTS} points")));
    }
    if request.points.iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e6) {
        return Err(bad("points", "points must be finite positions"));
    }
    let (reset_op, cutoff_op) = (op("reset_op", &request.reset_op)?, op("cutoff_op", &request.cutoff_op)?);
    let handle = session(&state, &id)?;
    let piece = identity(&handle, &wid, Some(request.epoch))?;
    let origin = piece.origin_in_machine_mm;
    let mut classes = Vec::with_capacity(request.points.len());
    let mut generation = 0;
    // Sub-batches keep each simulator query short; the simulator re-checks identity for every one.
    for chunk in request.points.chunks(POINTS_PER_QUERY) {
        let points_nm = chunk.iter().map(|p| [0, 1, 2].map(|i| nm(p[i] - origin[i]))).collect();
        let query = InspectQuery::Classify {
            workpiece: wid.clone(),
            epoch: piece.epoch,
            origin_nm: origin.map(nm),
            reset_op,
            cutoff_op,
            points_nm,
        };
        let reply: InspectionClassification = parse(&ask(&handle, params.client, query).await?)?;
        if generation != 0 && reply.generation != generation {
            return Err(stale("the simulator restarted while classifying"));
        }
        generation = reply.generation;
        classes.extend(reply.classes);
    }
    Ok(Json(InspectionClassification {
        piece_id: wid,
        generation,
        epoch: piece.epoch,
        serial: request.serial,
        revision: request.revision,
        classes,
    }))
}

/// `GET .../inspection/trace` query: at most one of `after` and `before`.
#[derive(Debug, Deserialize)]
pub struct TraceQuery {
    /// Records after this sequence.
    after: Option<u64>,
    /// Records before this sequence.
    before: Option<u64>,
    /// Most records (default and maximum 4096).
    limit: Option<u16>,
}

/// `GET /sessions/{id}/workpieces/{wid}/inspection/trace`: executed tool motion relative to the part.
pub async fn trace(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<TraceQuery>,
) -> Result<Json<PartTracePage>, ApiError> {
    let limit = query.limit.unwrap_or(MAX_TRACE_PAGE);
    if limit == 0 || limit > MAX_TRACE_PAGE {
        return Err(bad("limit", format!("limit is 1 to {MAX_TRACE_PAGE}")));
    }
    if query.after.is_some() && query.before.is_some() {
        return Err(bad("before", "give after or before, not both"));
    }
    let handle = session(&state, &id)?;
    identity(&handle, &wid, None)?;
    let request = InspectQuery::Trace { after: query.after, before: query.before, limit };
    Ok(Json(parse(&ask(&handle, None, request).await?)?))
}
