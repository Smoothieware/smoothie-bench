//! Material table routes (spec 06 section 6.13): the built-in library plus the user's materials. Air (byte 0)
//! and deleted materials are not listed.
use super::error::ApiError;
use super::Shared;
use crate::user_materials::MaterialError;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_types::api::ListPage;
use bench_workpiece::materials::{MaterialEntry, MaterialTable, MaterialView};

fn entries(state: &Shared) -> Result<Vec<MaterialView>, ApiError> {
    let table =
        MaterialTable::with_user(&state.config.data_dir).map_err(|e| ApiError::internal(e.to_string()))?;
    let builtins = MaterialTable::builtin().entries.len();
    Ok(table
        .entries
        .iter()
        .filter(|m| m.id.0 != 0 && !m.name.is_empty())
        .map(|m| MaterialView { is_builtin: usize::from(m.id.0) < builtins, ..MaterialView::from(m) })
        .collect())
}

fn one(state: &Shared, id: &str) -> Result<MaterialView, ApiError> {
    entries(state)?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| ApiError::not_found("not_found", format!("no material `{id}`")))
}

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
fn failure(error: MaterialError) -> ApiError {
    let message = error.to_string();
    match error {
        MaterialError::NotFound(_) => ApiError::not_found("not_found", message),
        MaterialError::ReadOnly(_) => ApiError::new(StatusCode::CONFLICT, "read_only", message),
        MaterialError::InUse(_) => ApiError::new(StatusCode::CONFLICT, "in_use", message),
        MaterialError::Invalid(field, why) => ApiError::validation(field, "invalid", why),
        MaterialError::Io(_) => ApiError::internal(message),
    }
}

/// `GET /materials`.
pub async fn list(State(state): State<Shared>) -> Result<Json<ListPage<MaterialView>>, ApiError> {
    Ok(Json(ListPage { items: entries(&state)?, next_cursor: None }))
}

/// `GET /materials/{id}`.
pub async fn get(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<MaterialView>, ApiError> {
    one(&state, &id).map(Json)
}

/// `PUT /materials/{id}`.
pub async fn put(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(entry): Json<MaterialEntry>,
) -> Result<Json<MaterialView>, ApiError> {
    if entry.name != id {
        return Err(ApiError::validation("/name", "immutable", "the name must match the path"));
    }
    state.materials.put(&state.config.data_dir, entry).map_err(failure)?;
    one(&state, &id).map(Json)
}

/// `DELETE /materials/{id}`: refused while a running session's workpiece is made of it.
pub async fn delete(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let user = state.sessions.list().into_iter().find_map(|session| {
        let snapshot = session.latest()?;
        let workpiece = snapshot.workpiece.as_ref()?;
        workpiece.materials_present.contains(&id).then(|| session.id.clone())
    });
    state.materials.remove(&state.config.data_dir, &id, user).map_err(failure)?;
    Ok(StatusCode::NO_CONTENT)
}
