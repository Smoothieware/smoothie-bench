//! The SD card file routes (spec 06 section 6.6.4).
use super::boards::{is_active, parse, store_error};
use super::error::ApiError;
use super::Shared;
use crate::sd_card::{Card, CardEntry, CardError};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_boards::card_images as sd_images;
use bench_config::board_api::{SdDirectoryRequest, SdEntry, SdEntryKind};
use bench_config::smoothie::{hex, sha256, utc_fields};
use bench_config::SdBacking;
use bench_types::api::ListPage;
use serde::Deserialize;

/// Largest file body.
pub const MAX_FILE_BYTES: usize = 512 * 1024 * 1024;

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
pub(super) fn card_error(error: CardError) -> ApiError {
    let message = error.to_string();
    match error {
        CardError::PathInvalid(_) => ApiError::new(StatusCode::BAD_REQUEST, "sd_path_invalid", message),
        CardError::NotFound(_) => ApiError::not_found("sd_file_not_found", message),
        CardError::NotEmpty(_) => ApiError::new(StatusCode::CONFLICT, "directory_not_empty", message),
        CardError::WrongKind(_) => ApiError::new(StatusCode::CONFLICT, "file_exists", message),
        CardError::Io(_) => ApiError::internal(message),
    }
}

pub(super) fn card(state: &Shared, id: &str) -> Result<Card, ApiError> {
    let board = parse(id)?;
    state.boards.read(&board).map_err(|e| store_error(&e))?;
    Ok(Card::new(state.boards.folder(&board).join("sd")))
}

fn tag(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&sha256(bytes)))
}

pub(super) fn entry(entry: CardEntry) -> SdEntry {
    let (y, mo, d, h, mi, s) = utc_fields(entry.modified_at);
    SdEntry {
        name: entry.name,
        path: entry.path,
        kind: if entry.is_directory { SdEntryKind::Directory } else { SdEntryKind::File },
        size_bytes: entry.size_bytes,
        modified_at: format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"),
    }
}

/// After a bench change of a stopped image-backed card the folder is newer than the image.
pub(super) fn changed(state: &Shared, id: &str) -> Result<(), ApiError> {
    let board = parse(id)?;
    let definition = state.boards.read(&board).map_err(|e| store_error(&e))?;
    if matches!(definition.sd, SdBacking::Image { .. }) && !is_active(state, &board) {
        sd_images::mark_changed(&state.boards.folder(&board))
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    Ok(())
}

/// Query of the listing.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// Folder (default: the root).
    #[serde(default)]
    path: String,
}

/// `GET /boards/{id}/sd/files`.
pub async fn list(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<ListQuery>,
) -> Result<Json<ListPage<SdEntry>>, ApiError> {
    let entries = card(&state, &id)?.list(&query.path).map_err(card_error)?;
    Ok(Json(ListPage { items: entries.into_iter().map(entry).collect(), next_cursor: None }))
}

/// Query of a download.
#[derive(Debug, Deserialize)]
pub struct ReadQuery {
    /// Send a text media type.
    #[serde(default)]
    as_text: bool,
}

/// `GET /boards/{id}/sd/files/{*path}`.
pub async fn read(
    State(state): State<Shared>,
    Path((id, path)): Path<(String, String)>,
    Query(query): Query<ReadQuery>,
) -> Result<Response, ApiError> {
    let bytes = card(&state, &id)?.read(&path).map_err(card_error)?;
    let media = if query.as_text { "text/plain; charset=utf-8" } else { "application/octet-stream" };
    let etag = HeaderValue::from_str(&format!("\"{}\"", tag(&bytes)))
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let headers = [(header::CONTENT_TYPE, HeaderValue::from_static(media)), (header::ETAG, etag)];
    Ok((headers, bytes).into_response())
}

/// The content tag named by an optional `If-Match: "sha256:..."` header. One quoted strong tag is understood;
/// anything else is refused, never treated as absent, because the client asked for a protected change.
fn expected_tag(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let malformed = || {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_precondition",
            "If-Match must be one quoted file tag as returned by a read",
        )
    };
    let mut values = headers.get_all(header::IF_MATCH).iter();
    let Some(value) = values.next() else { return Ok(None) };
    if values.next().is_some() {
        return Err(malformed());
    }
    value
        .to_str()
        .ok()
        .and_then(|text| text.trim().strip_prefix('"')?.strip_suffix('"'))
        .filter(|tag| !tag.is_empty() && !tag.contains(['"', ',']))
        .map(|tag| Some(tag.to_owned()))
        .ok_or_else(malformed)
}

/// Refuses a change when the file is missing or no longer has the `wanted` content. Call it under the board lock.
fn require_match(card: &Card, path: &str, wanted: Option<&str>) -> Result<(), ApiError> {
    let Some(wanted) = wanted else { return Ok(()) };
    let current = match card.read(path) {
        Ok(bytes) => Some(tag(&bytes)),
        Err(CardError::NotFound(_)) => None,
        Err(e) => return Err(card_error(e)),
    };
    if current.as_deref() == Some(wanted) {
        return Ok(());
    }
    Err(ApiError::new(
        StatusCode::PRECONDITION_FAILED,
        "stale_file",
        if current.is_some() {
            "the file changed since it was read"
        } else {
            "the file is no longer on the card"
        },
    ))
}

/// `PUT /boards/{id}/sd/files/{*path}`.
pub async fn write(
    State(state): State<Shared>,
    Path((id, path)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let wanted = expected_tag(&headers)?;
    let card = card(&state, &id)?;
    let _lock = state.boards.lock();
    require_match(&card, &path, wanted.as_deref())?;
    card.write(&path, &body).map_err(card_error)?;
    changed(&state, &id)?;
    let etag = HeaderValue::from_str(&format!("\"{}\"", tag(&body)))
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok((StatusCode::NO_CONTENT, [(header::ETAG, etag)]).into_response())
}

/// Query of a delete.
#[derive(Debug, Deserialize)]
pub struct DeleteQuery {
    /// Delete `config.ini` too.
    #[serde(default)]
    force: bool,
}

/// `DELETE /boards/{id}/sd/files/{*path}`: with `If-Match` only the exact content that was read is deleted.
pub async fn delete(
    State(state): State<Shared>,
    Path((id, path)): Path<(String, String)>,
    Query(query): Query<DeleteQuery>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let wanted = expected_tag(&headers)?;
    let card = card(&state, &id)?;
    // FAT names ignore case.
    if path.eq_ignore_ascii_case("config.ini") && !query.force {
        return Err(ApiError::new(StatusCode::CONFLICT, "protected_file", "deleting config.ini needs force"));
    }
    let _lock = state.boards.lock();
    require_match(&card, &path, wanted.as_deref())?;
    card.delete(&path).map_err(card_error)?;
    changed(&state, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /boards/{id}/sd/directories`.
pub async fn make_directory(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<SdDirectoryRequest>,
) -> Result<StatusCode, ApiError> {
    let card = card(&state, &id)?;
    let _lock = state.boards.lock();
    card.make_directory(&request.path).map_err(card_error)?;
    changed(&state, &id)?;
    Ok(StatusCode::CREATED)
}
