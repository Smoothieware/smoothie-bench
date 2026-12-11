//! The tool library routes (spec 06 section 6.13).
use super::error::ApiError;
use super::Shared;
use crate::user_tools::ToolError;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_config::definition::peripherals::PeripheralDefinition;
use bench_config::tool_library::{LibraryTool, ToolFile, ToolImport};
use bench_config::{ToolDefinition, ToolLibrary};
use bench_types::api::ListPage;
use bench_types::ToolId;
use std::collections::{BTreeMap, BTreeSet};

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
fn failure(error: ToolError) -> ApiError {
    let message = error.to_string();
    match error {
        ToolError::NotFound(_) => ApiError::not_found("tool_not_found", message),
        ToolError::ReadOnly(_) => ApiError::new(StatusCode::CONFLICT, "read_only", message),
        ToolError::InUse(_) => ApiError::new(StatusCode::CONFLICT, "in_use", message),
        ToolError::Invalid(field, why) => ApiError::validation(field, "invalid", why),
        ToolError::Io(_) => ApiError::internal(message),
    }
}

fn library(state: &Shared) -> Result<ToolLibrary, ApiError> {
    ToolLibrary::with_user(&state.config.data_dir).map_err(ApiError::internal)
}

/// The stored machines naming each tool, as a mount's default or in a tool changer slot.
fn users(state: &Shared) -> BTreeMap<ToolId, Vec<String>> {
    let mut users: BTreeMap<ToolId, Vec<String>> = BTreeMap::new();
    for machine in state.library.ids() {
        let Ok(stored) = state.library.read(&machine) else { continue };
        let definition = &stored.definition;
        let mounted = definition.tools.iter().filter_map(|mount| mount.default_tool.clone());
        let slotted = definition.peripherals.iter().flat_map(|peripheral| match peripheral {
            PeripheralDefinition::ToolChanger(changer) => changer.slots.as_slice(),
            _ => &[],
        });
        let named: BTreeSet<ToolId> =
            mounted.chain(slotted.filter_map(|slot| slot.tool_id.clone())).collect();
        for tool in named {
            users.entry(tool).or_default().push(machine.clone());
        }
    }
    users
}

fn view(tool: &ToolDefinition, users: &BTreeMap<ToolId, Vec<String>>) -> LibraryTool {
    LibraryTool {
        tool: tool.clone(),
        is_builtin: ToolLibrary::builtin().get(&tool.id).is_some(),
        used_by: users.get(&tool.id).cloned().unwrap_or_default(),
    }
}

/// `GET /tools`.
pub async fn list(State(state): State<Shared>) -> Result<Json<ListPage<LibraryTool>>, ApiError> {
    let users = users(&state);
    let items = library(&state)?.iter().map(|tool| view(tool, &users)).collect();
    Ok(Json(ListPage { items, next_cursor: None }))
}

/// `GET /tools/{id}`.
pub async fn get(State(state): State<Shared>, Path(id): Path<String>) -> Result<Json<LibraryTool>, ApiError> {
    library(&state)?
        .get(&ToolId::new(id.as_str()))
        .map(|tool| Json(view(tool, &users(&state))))
        .ok_or_else(|| failure(ToolError::NotFound(id)))
}

/// `PUT /tools/{id}`.
pub async fn put(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(tool): Json<ToolDefinition>,
) -> Result<Json<LibraryTool>, ApiError> {
    if tool.id.as_str() != id {
        return Err(ApiError::validation("/id", "immutable", "the id must match the path"));
    }
    state.tools.put(&state.config.data_dir, tool.clone()).map_err(failure)?;
    Ok(Json(view(&tool, &users(&state))))
}

/// `DELETE /tools/{id}`: refused while a stored machine mounts the tool or keeps it in a slot.
pub async fn delete(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let tool_id = ToolId::new(id.as_str());
    let users = users(&state).remove(&tool_id).unwrap_or_default();
    state.tools.remove(&state.config.data_dir, &tool_id, &users).map_err(failure)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /tools/export`: the user's tools as JSON.
pub async fn export(State(state): State<Shared>) -> Result<Json<ToolFile>, ApiError> {
    let user = ToolLibrary::user(&state.config.data_dir).map_err(ApiError::internal)?;
    Ok(Json(ToolFile { tool: user.iter().cloned().collect() }))
}

/// `POST /tools/import`.
pub async fn import(
    State(state): State<Shared>,
    Json(file): Json<ToolFile>,
) -> Result<Json<ToolImport>, ApiError> {
    let (imported, collisions) = state.tools.import(&state.config.data_dir, file.tool).map_err(failure)?;
    Ok(Json(ToolImport { imported, collisions }))
}
