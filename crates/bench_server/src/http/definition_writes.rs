//! Writing machine definitions (spec 06 section 6.12): create, replace, merge-patch, delete, duplicate, create
//! from a template, validate without storing and export. Only a definition without error findings is stored.
use super::board_access::BoardAccess;
use super::boards::add_board;
use super::definitions::{definition_response, library_error};
use super::error::ApiError;
use super::templates;
use super::Shared;
use crate::definition_library::{id_from_name, is_valid_id, Stored};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_config::board_api::{CreateBoardRequest, InitialFiles};
use bench_config::check::api::ValidationReport;
use bench_config::delta_workspace::{workspace_radius_at_z, WorkspaceProfile};
use bench_config::{to_toml, validate, DefinitionValidation, MachineDefinition};
use bench_types::api::{DuplicateRequest, FromTemplateRequest};
use bench_types::MachineId;
use serde::Deserialize;
use serde_json::{json, Value};

fn invalid_body(message: impl Into<String>) -> ApiError {
    ApiError::validation("", "schema", message)
}

/// A definition from a request body; an absent or empty `machine_id` is derived from the name.
pub(crate) fn from_value(mut body: Value) -> Result<MachineDefinition, ApiError> {
    let name = body.get("name").and_then(Value::as_str).map(str::to_owned);
    if let (Some(object), Some(name)) = (body.as_object_mut(), name) {
        if object.get("machine_id").and_then(Value::as_str).is_none_or(str::is_empty) {
            object.insert("machine_id".into(), id_from_name(&name).into());
        }
    }
    let definition: MachineDefinition =
        serde_json::from_value(body).map_err(|e| invalid_body(e.to_string()))?;
    if is_valid_id(definition.machine_id.as_str()) {
        Ok(definition)
    } else {
        Err(ApiError::invalid_id(definition.machine_id.as_str()))
    }
}

pub(super) fn check(state: &Shared, definition: &MachineDefinition) -> DefinitionValidation {
    let boards = state.library.board_definitions(definition.machine_id.as_str());
    DefinitionValidation::new(validate(definition, &boards))
}

/// Refuses a definition with error findings.
pub(super) fn require_valid(state: &Shared, definition: &MachineDefinition) -> Result<(), ApiError> {
    let errors = check(state, definition).errors;
    if errors.is_empty() {
        return Ok(());
    }
    let violations: Vec<Value> =
        errors.iter().map(|f| json!({ "pointer": f.path, "code": f.code, "message": f.message })).collect();
    Err(ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
        "machine definition is not valid",
    )
    .with_details(json!({ "violations": violations })))
}

/// The revision of an `If-Match: "rev-N"` header.
pub(super) fn if_match(headers: &HeaderMap) -> Result<u64, ApiError> {
    headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim_matches('"').strip_prefix("rev-"))
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::PRECONDITION_FAILED,
                "stale_revision",
                "If-Match: \"rev-N\" is required",
            )
        })
}

pub(super) fn created(stored: &Stored) -> Result<Response, ApiError> {
    let mut response = definition_response(stored)?;
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

/// `POST /machines`.
pub async fn create(State(state): State<Shared>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let definition = from_value(body)?;
    require_valid(&state, &definition)?;
    created(&state.library.create(&definition, None).map_err(library_error)?)
}

pub(super) fn store_replacement(
    state: &Shared,
    id: &str,
    definition: &MachineDefinition,
    revision: u64,
) -> Result<Response, ApiError> {
    if definition.machine_id.as_str() != id {
        return Err(ApiError::validation("/machine_id", "immutable", "the machine id cannot change"));
    }
    require_valid(state, definition)?;
    definition_response(&state.library.replace(definition, revision).map_err(library_error)?)
}

fn stored(state: &Shared, id: &str) -> Result<Stored, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::invalid_id(id));
    }
    state.library.read(id).map_err(library_error)
}

/// `PUT /machines/{id}`.
pub async fn replace(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    stored(&state, &id)?;
    let revision = if_match(&headers)?;
    store_replacement(&state, &id, &from_value(body)?, revision)
}

/// JSON Merge Patch (RFC 7386): `null` removes a member, objects merge, everything else replaces.
pub(super) fn merge(target: &mut Value, patch: Value) {
    let Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    let Some(object) = target.as_object_mut() else { return };
    for (key, value) in patch {
        if value.is_null() {
            object.remove(&key);
        } else {
            merge(object.entry(key).or_insert(Value::Null), value);
        }
    }
}

/// `PATCH /machines/{id}`.
pub async fn patch(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(change): Json<Value>,
) -> Result<Response, ApiError> {
    let current = stored(&state, &id)?;
    let revision = if_match(&headers)?;
    for field in ["revision", "id", "machine_id", "schema_version"] {
        if change.get(field).is_some() {
            return Err(ApiError::validation(
                &format!("/{field}"),
                "immutable",
                "this field cannot be patched",
            ));
        }
    }
    let mut value =
        serde_json::to_value(&current.definition).map_err(|e| ApiError::internal(e.to_string()))?;
    merge(&mut value, change);
    store_replacement(&state, &id, &from_value(value)?, revision)
}

/// `DELETE /machines/{id}`.
pub async fn delete(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    if let Some(session) = state.sessions.list().into_iter().find(|s| s.machine_id == id) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "in_use",
            format!("session {} runs this machine", session.id),
        ));
    }
    state.library.remove(&id).map_err(library_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// A copy of `definition` under a new name and id.
fn renamed(
    mut definition: MachineDefinition,
    name: String,
    id: Option<String>,
) -> Result<MachineDefinition, ApiError> {
    if name.trim().is_empty() {
        return Err(ApiError::validation("/name", "required", "a name is required"));
    }
    let id = id.unwrap_or_else(|| id_from_name(&name));
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    definition.machine_id = MachineId::new(id);
    definition.name = name;
    Ok(definition)
}

/// `POST /machines/{id}/duplicate`.
pub async fn duplicate(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<DuplicateRequest>,
) -> Result<Response, ApiError> {
    let source = stored(&state, &id)?;
    let copy = renamed(source.definition, request.name, request.id)?;
    created(&state.library.create(&copy, source.template_of).map_err(library_error)?)
}

/// `POST /machines/from_template`.
pub async fn from_template(
    State(state): State<Shared>,
    Json(request): Json<FromTemplateRequest>,
) -> Result<Response, ApiError> {
    let definition = templates::definition(&state, &request.template_id)?;
    let definition = renamed(definition, request.name, request.id)?;
    require_valid(&state, &definition)?;
    let stored = state.library.create(&definition, Some(request.template_id)).map_err(library_error)?;
    if request.create_board {
        let board = CreateBoardRequest {
            machine_id: definition.machine_id.clone(),
            name: definition.name.clone(),
            board_id: None,
            sd: None,
            ports: None,
            acknowledge_lan_exposure: false,
            autostart: false,
            initial_files: InitialFiles::Generate,
        };
        if let Err(error) = add_board(&state, board) {
            // A template machine comes with its board or not at all.
            state.library.remove(definition.machine_id.as_str()).map_err(library_error)?;
            return Err(error);
        }
    }
    created(&stored)
}

/// Query of the validate route.
#[derive(Debug, Deserialize)]
pub struct ValidateQuery {
    board_id: Option<String>,
}

/// `POST /machines/validate`; with `?board_id=` also the check against that board's files.
pub async fn check_body(
    State(state): State<Shared>,
    Query(query): Query<ValidateQuery>,
    Json(body): Json<Value>,
) -> Result<Json<ValidationReport>, ApiError> {
    let definition = from_value(body)?;
    let compatibility = match &query.board_id {
        Some(id) => Some(BoardAccess::open(&state, id)?.report(Some(&definition), None)?),
        None => None,
    };
    let DefinitionValidation { errors, warnings } = check(&state, &definition);
    Ok(Json(ValidationReport { errors, warnings, compatibility }))
}

/// `POST /machines/workspace`: the reachable radius over height of an unsaved linear delta; empty otherwise.
pub async fn workspace(Json(body): Json<Value>) -> Result<Json<WorkspaceProfile>, ApiError> {
    Ok(Json(workspace_radius_at_z(&from_value(body)?)))
}

fn toml_response(definition: &MachineDefinition) -> Result<Response, ApiError> {
    let text = to_toml(definition).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "application/toml")], text).into_response())
}

/// `GET /machines/{id}/export`.
pub async fn export(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    toml_response(&stored(&state, &id)?.definition)
}

/// `POST /machines/export_toml`.
pub async fn export_unsaved(Json(body): Json<Value>) -> Result<Response, ApiError> {
    toml_response(&from_value(body)?)
}
