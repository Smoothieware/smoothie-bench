//! Stream independent tile responses using the same representations as the single-tile routes.
use super::error::ApiError;
use super::{session, surfaces, workpiece, Shared};
use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_workpiece::resolution::{geometry::COARSEST_LEVEL, precision::MIN_PRECISION_LEVEL};
use bench_workpiece::{Axis, TileId};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_TILES: usize = 256;
const MAX_PART_BYTES: usize = 256 * 1024 * 1024;
static NEXT_BOUNDARY: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Representation {
    Intervals,
    Heightfield,
    Mesh,
}

impl Representation {
    fn suffix(self) -> &'static str {
        match self {
            Self::Intervals => "",
            Self::Heightfield => "/heightfield",
            Self::Mesh => "/mesh",
        }
    }
}

#[derive(Deserialize)]
pub(super) struct TileBatch {
    tiles: Vec<String>,
    #[serde(default)]
    if_none_match: HashMap<String, String>,
    representation: Representation,
}

#[derive(Default, Serialize)]
struct Summary {
    unchanged: Vec<String>,
    missing: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    busy: Vec<String>,
}

struct Batch {
    state: Shared,
    session: String,
    workpiece: String,
    request: std::vec::IntoIter<(TileId, Option<HeaderValue>)>,
    representation: Representation,
    boundary: String,
    summary: Summary,
}

pub(super) async fn fetch(
    State(state): State<Shared>,
    Path((session, workpiece)): Path<(String, String)>,
    Json(input): Json<TileBatch>,
) -> Result<Response, ApiError> {
    if input.tiles.len() > MAX_TILES || input.if_none_match.len() > MAX_TILES {
        return Err(ApiError::validation("/tiles", "too_many_tiles", "at most 256 tile ids may be sent"));
    }
    let mut seen = HashSet::new();
    let mut requests = Vec::with_capacity(input.tiles.len());
    for (index, name) in input.tiles.into_iter().enumerate() {
        let id: TileId = name.parse().map_err(|error: String| {
            ApiError::validation(&format!("/tiles/{index}"), "invalid_tile_id", error)
        })?;
        let valid_surface = match input.representation {
            Representation::Intervals => true,
            Representation::Heightfield => {
                id.axis == Axis::Z && (MIN_PRECISION_LEVEL..=COARSEST_LEVEL).contains(&id.level)
            }
            Representation::Mesh => id.axis == Axis::Z && (0..=COARSEST_LEVEL).contains(&id.level),
        };
        if !valid_surface {
            return Err(ApiError::validation(
                &format!("/tiles/{index}"),
                "unsupported",
                "surfaces require a Z tile at a supported level",
            ));
        }
        if !seen.insert(id) {
            continue;
        }
        let etag = input
            .if_none_match
            .get(&name)
            .map(|tag| {
                let value = if tag.starts_with('"') || tag.starts_with("W/\"") {
                    tag.clone()
                } else {
                    format!(r#""{tag}""#)
                };
                HeaderValue::from_str(&value).map_err(|_| {
                    ApiError::validation("/if_none_match", "invalid_etag", "invalid tile entity tag")
                })
            })
            .transpose()?;
        requests.push((id, etag));
    }
    let handle = session::session(&state, &session)?;
    workpiece::summary(&handle, &workpiece)?;
    let ids = if matches!(input.representation, Representation::Mesh) && !requests.is_empty() {
        None
    } else {
        Some(requests.iter().map(|(id, _)| *id))
    };
    if !handle
        .tiles
        .preflight(ids)
        .map_err(|error| workpiece::tile_read_error(error, ApiError::simulator_unavailable))?
    {
        return Err(workpiece::no_store());
    }
    let serial = NEXT_BOUNDARY.fetch_add(1, Ordering::Relaxed);
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    let boundary = format!("smoothie-bench-{nanos:x}-{serial:x}");
    let media_type = format!("multipart/mixed; boundary={boundary}");
    let batch = Batch {
        state,
        session,
        workpiece,
        request: requests.into_iter(),
        representation: input.representation,
        boundary,
        summary: Summary::default(),
    };
    let body = Body::from_stream(stream::unfold(Some(batch), |state| async move {
        let mut batch = state?;
        match next_part(&mut batch).await {
            Ok(Some(part)) => Some((Ok(part), Some(batch))),
            Ok(None) => Some((finish(&batch), None)),
            Err(error) => Some((Err(io::Error::other(error.message)), None)),
        }
    }));
    Ok(([(header::CONTENT_TYPE, media_type), (header::CACHE_CONTROL, "no-store".to_owned())], body)
        .into_response())
}

async fn next_part(batch: &mut Batch) -> Result<Option<Bytes>, ApiError> {
    for (id, tag) in batch.request.by_ref() {
        let name = id.to_string();
        let path = Path((
            batch.session.clone(),
            batch.workpiece.clone(),
            id.axis.letter().to_string(),
            id.level,
            id.u,
            id.v,
            id.w,
        ));
        let mut headers = HeaderMap::new();
        if let Some(tag) = tag {
            headers.insert(header::IF_NONE_MATCH, tag);
        }
        let state = State(batch.state.clone());
        let response = match batch.representation {
            Representation::Intervals => workpiece::tile(state, path, headers).await,
            Representation::Heightfield => workpiece::heightfield(state, path, headers).await,
            Representation::Mesh => surfaces::tile_mesh(state, path, headers).await,
        };
        let response = match response {
            Ok(response) if response.status() == StatusCode::NOT_MODIFIED => {
                batch.summary.unchanged.push(name);
                continue;
            }
            Err(error) if error.code == "tile_not_found" => {
                batch.summary.missing.push(name);
                continue;
            }
            Err(error) if error.code == "tile_busy" => {
                // HTTP headers have already been sent. Preserve this tile for a client retry.
                batch.summary.busy.push(name);
                continue;
            }
            response => response?,
        };
        let (parts, body) = response.into_parts();
        let header = |name| {
            parts
                .headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| ApiError::internal("tile response is missing a multipart header"))
        };
        let payload =
            to_bytes(body, MAX_PART_BYTES).await.map_err(|error| ApiError::internal(error.to_string()))?;
        let mut part = format!(
            "--{}\r\nContent-Type: {}\r\nContent-Location: /api/v1/sessions/{}/workpieces/{}/tiles/{}{}\r\nETag: {}\r\nContent-Length: {}\r\n\r\n",
            batch.boundary, header(header::CONTENT_TYPE)?, batch.session, batch.workpiece,
            name, batch.representation.suffix(), header(header::ETAG)?, payload.len(),
        ).into_bytes();
        part.extend_from_slice(&payload);
        part.extend_from_slice(b"\r\n");
        return Ok(Some(part.into()));
    }
    Ok(None)
}

fn finish(batch: &Batch) -> Result<Bytes, io::Error> {
    let summary = serde_json::to_string(&batch.summary).map_err(io::Error::other)?;
    Ok(format!(
        "--{}\r\nContent-Type: application/json\r\n\r\n{summary}\r\n--{}--\r\n",
        batch.boundary, batch.boundary
    )
    .into())
}
