//! The workshop routes (plan 20 section 20.7). Handlers translate; rules live in `bench_workshop`.
use super::error::ApiError;
use super::Shared;
use crate::workshops::WorkshopError;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_workshop::catalogue;
use bench_workshop::command::{CommandBatch, CommandOutcome};
use bench_workshop::model::{Workshop, WorkshopId};
use bench_workshop::store::StoreError;
use serde::Deserialize;
use serde_json::json;

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
fn failure(error: WorkshopError) -> ApiError {
    let message = error.to_string();
    match error {
        // A refusal is shown to the player as it is: one plain sentence, without the code name.
        WorkshopError::Refused(refusal) => {
            ApiError::new(StatusCode::CONFLICT, refusal.code.as_str(), refusal.message.clone())
                .with_details(json!({ "item_ids": refusal.item_ids }))
        }
        WorkshopError::Store(StoreError::NotFound(_)) => ApiError::not_found("workshop_not_found", message),
        WorkshopError::Store(StoreError::Exists(_)) => {
            ApiError::new(StatusCode::CONFLICT, "workshop_exists", message)
        }
        WorkshopError::Store(StoreError::BadId(_)) => {
            ApiError::validation("/workshop_id", "invalid", message)
        }
        WorkshopError::Store(StoreError::Io(_)) => ApiError::internal(message),
    }
}

/// Parses the optional `If-Match: "rev-N"` header.
fn expected_revision(headers: &HeaderMap) -> Result<Option<u64>, ApiError> {
    if !headers.contains_key(header::IF_MATCH) {
        return Ok(None);
    }
    super::definition_writes::if_match(headers).map(Some)
}

fn with_etag(workshop: &Workshop) -> Response {
    let mut response = Json(workshop).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!("\"rev-{}\"", workshop.revision)) {
        response.headers_mut().insert(header::ETAG, value);
    }
    response
}

/// `GET /workshops`.
pub async fn list(State(state): State<Shared>) -> Result<Json<serde_json::Value>, ApiError> {
    let ids = state.workshops.list().map_err(failure)?;
    Ok(Json(json!({ "items": ids })))
}

/// Body of `POST /workshops`.
#[derive(Debug, Deserialize)]
pub struct CreateRequest {
    /// Id of the new workshop; `default` when absent.
    pub workshop_id: Option<String>,
}

/// `POST /workshops`: creates the starter workshop.
pub async fn create(
    State(state): State<Shared>,
    Json(body): Json<CreateRequest>,
) -> Result<Response, ApiError> {
    let id = WorkshopId(body.workshop_id.unwrap_or_else(|| "default".into()));
    let shop = state.workshops.create(&id).map_err(failure)?;
    let mut response = with_etag(&shop);
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

/// `GET /workshops/{id}`. The `default` workshop is created on first read.
pub async fn get(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    Ok(with_etag(&state.workshops.snapshot(&WorkshopId(id)).map_err(failure)?))
}

/// `DELETE /workshops/{id}`.
pub async fn delete(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    state.workshops.delete(&WorkshopId(id)).map_err(failure)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /workshops/{id}/commands`.
pub async fn commands(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(batch): Json<CommandBatch>,
) -> Result<Json<CommandOutcome>, ApiError> {
    let expected = expected_revision(&headers)?;
    let id = WorkshopId(id);
    let _order = super::workshop_poses::ORDER.lock().await;
    let before = state.workshops.get(&id).map_err(failure)?;
    let outcome = state.workshops.apply(&id, &batch, expected).map_err(failure)?;
    let after = state.workshops.get(&id).map_err(failure)?;
    if let Err(refused) = super::workshop_poses::follow(&state, &before, &after).await {
        // A nudge the simulator refuses never happened.
        state.workshops.undo(&id).map_err(failure)?;
        return Err(refused);
    }
    super::workshop_holds::report_later(&state);
    Ok(Json(outcome))
}

/// `POST /workshops/{id}/check`: a dry run.
pub async fn check(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(batch): Json<CommandBatch>,
) -> Result<StatusCode, ApiError> {
    state.workshops.check(&WorkshopId(id), &batch).map_err(failure)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /workshops/{id}/undo`.
pub async fn undo(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CommandOutcome>, ApiError> {
    let id = WorkshopId(id);
    let _order = super::workshop_poses::ORDER.lock().await;
    let before = state.workshops.get(&id).map_err(failure)?;
    let outcome = state.workshops.undo_at(&id, expected_revision(&headers)?).map_err(failure)?;
    let after = state.workshops.get(&id).map_err(failure)?;
    if let Err(error) = super::workshop_poses::follow(&state, &before, &after).await {
        super::workshop_holds::report_later(&state);
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "workshop.committed_sync_failed",
            "History changed, but the simulator could not follow. Check the machine before continuing.",
        ).with_details(json!({ "revision": outcome.revision, "cause": format!("{error:?}") })));
    }
    super::workshop_holds::report_later(&state);
    Ok(Json(outcome))
}

/// `POST /workshops/{id}/redo`.
pub async fn redo(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CommandOutcome>, ApiError> {
    let id = WorkshopId(id);
    let _order = super::workshop_poses::ORDER.lock().await;
    let before = state.workshops.get(&id).map_err(failure)?;
    let outcome = state.workshops.redo_at(&id, expected_revision(&headers)?).map_err(failure)?;
    let after = state.workshops.get(&id).map_err(failure)?;
    if let Err(error) = super::workshop_poses::follow(&state, &before, &after).await {
        super::workshop_holds::report_later(&state);
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "workshop.committed_sync_failed",
            "History changed, but the simulator could not follow. Check the machine before continuing.",
        ).with_details(json!({ "revision": outcome.revision, "cause": format!("{error:?}") })));
    }
    super::workshop_holds::report_later(&state);
    Ok(Json(outcome))
}

/// `GET /shop/catalogue`: every item kind; the shop lists those with `for_sale`.
pub async fn shop_catalogue() -> impl IntoResponse {
    use axum::body::Bytes;
    static BODY: std::sync::OnceLock<Bytes> = std::sync::OnceLock::new();
    let body = BODY.get_or_init(|| {
        let value = json!({ "items": catalogue::entries() });
        Bytes::from(serde_json::to_vec(&value).expect("JSON value"))
    });
    ([(header::CONTENT_TYPE, "application/json")], body.clone())
}
