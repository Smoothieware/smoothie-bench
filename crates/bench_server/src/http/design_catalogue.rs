//! Read-only catalogue routes of the machine-design wizard.
use super::{error::ApiError, Shared};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use bench_design::{Catalogue, CatalogueIssue};
use sha2::{Digest, Sha256};

pub(super) fn catalogue(result: &Result<Catalogue, Vec<CatalogueIssue>>) -> Result<&Catalogue, ApiError> {
    result.as_ref().map_err(|issues| {
        let message = issues
            .iter()
            .map(|issue| format!("{}: {}", issue.path, issue.message))
            .collect::<Vec<_>>()
            .join("\n");
        ApiError::internal(message)
    })
}

/// The startup snapshot of shipped and user entries, including any rejected overlay paths.
pub async fn list(State(state): State<Shared>, headers: HeaderMap) -> Result<Response, ApiError> {
    // Each server owns a different startup snapshot, including local overlays.
    let view = catalogue(&state.design_catalogue)?.view();
    let body = state
        .catalogue_body
        .get_or_init(|| serde_json::to_vec(view).map(Encoded::new))
        .as_ref()
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let mut response = cached_response(&headers, "application/json", body);
    response.extensions_mut().insert(super::compression::Revalidatable);
    Ok(response)
}

/// A schematic thumbnail generated from the same shapes and defaults as the 3D preview.
pub async fn asset(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let entry = catalogue(&state.design_catalogue)?.get(&id).ok_or_else(|| {
        ApiError::not_found("catalogue_asset_not_found", format!("no catalogue asset {id:?}"))
    })?;
    let body = bench_design::thumbnail_png(entry).map_err(ApiError::internal)?;
    Ok(cached_response(&headers, "image/png", &Encoded::new(body)))
}

pub(super) struct Encoded {
    bytes: Bytes,
    tag: String,
}

impl Encoded {
    fn new(body: Vec<u8>) -> Self {
        let tag = format!("\"{:x}\"", Sha256::digest(&body));
        Self { bytes: Bytes::from(body), tag }
    }
}

fn cached_response(request: &HeaderMap, content_type: &'static str, body: &Encoded) -> Response {
    let tag = body.tag.as_str();
    // The compressed and uncompressed responses have equivalent content and share a weak validator.
    let unchanged = request
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|value| value == "*" || value.strip_prefix("W/").unwrap_or(value) == tag);
    let validators =
        [(header::ETAG, format!("W/{tag}")), (header::CACHE_CONTROL, "private, no-cache".to_owned())];
    if unchanged {
        (StatusCode::NOT_MODIFIED, validators).into_response()
    } else {
        (validators, [(header::CONTENT_TYPE, content_type)], body.bytes.clone()).into_response()
    }
}
