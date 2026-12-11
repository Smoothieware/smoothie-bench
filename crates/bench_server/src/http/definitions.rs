//! Reading definitions, templates and board files (spec 06 sections 6.6 and 6.12): the library's machine
//! definitions, and a board's `config.ini` and `simulation.ini` from
//! `<data_dir>/fleet/<board_id>/sd/` with their parse diagnostics. Definition writes are in
//! `definition_writes.rs`.
use super::board_access::BoardAccess;
use super::error::ApiError;
use super::Shared;
use crate::definition_library::{is_valid_id, LibraryError, Stored};
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_config::smoothie::files::utc_fields;
use bench_config::smoothie::reader::{hex, sha256};
use bench_config::smoothie::BoardFile;
use bench_config::smoothie::{check_module_policy, ConfigDocument, SimulationDocument};
use bench_config::{FindingSeverity, MachineDefinition};
use bench_types::api::{BoardFileView, FileDiagnostic, ListPage, MachineSummary};
use bench_types::BoardId;
use std::time::SystemTime;

fn summary(state: &Shared, id: String) -> MachineSummary {
    match state.library.read(&id) {
        Ok(stored) => {
            let def = &stored.definition;
            MachineSummary {
                name: def.name.clone(),
                kinematics: kinematics(def),
                board_ids: board_ids(def),
                family_tags: family_tags(def),
                axis_count: u32::try_from(def.axes.len()).unwrap_or(u32::MAX),
                revision: stored.revision,
                updated_at: rfc3339(stored.updated_at),
                template_of: stored.template_of,
                error: None,
                id,
            }
        }
        Err(error) => MachineSummary { id, error: Some(error.to_string()), ..MachineSummary::default() },
    }
}

fn family_tags(def: &MachineDefinition) -> Vec<String> {
    def.processes.iter().filter_map(|p| word(&p.process)).collect()
}

pub(crate) fn kinematics(def: &MachineDefinition) -> String {
    serde_json::to_value(&def.kinematics)
        .ok()
        .and_then(|v| v.get("type").and_then(|k| k.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

fn board_ids(def: &MachineDefinition) -> Vec<String> {
    let mut ids: Vec<String> =
        def.actuators.iter().map(|a| a.board.as_ref().map_or("board0", BoardId::as_str).to_owned()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// `GET /machines`: every `<id>.toml` of the machines folder, by id; a file that does not load is listed with
/// its error.
pub async fn list_machines(State(state): State<Shared>) -> Json<ListPage<MachineSummary>> {
    let items = state.library.ids().into_iter().map(|id| summary(&state, id)).collect();
    Json(ListPage { items, next_cursor: None })
}

/// The wire word of a unit enum value.
pub(crate) fn word<T: serde::Serialize>(value: &T) -> Option<String> {
    serde_json::to_value(value).ok()?.as_str().map(str::to_owned)
}

/// A library failure as the API reports it.
#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
pub(crate) fn library_error(error: LibraryError) -> ApiError {
    let message = error.to_string();
    let (status, code) = match &error {
        LibraryError::NotFound(_) => (StatusCode::NOT_FOUND, "machine_not_found"),
        LibraryError::IdTaken(_) => (StatusCode::CONFLICT, "id_taken"),
        LibraryError::Stale { .. } => (StatusCode::PRECONDITION_FAILED, "stale_revision"),
        LibraryError::InUse(_) => (StatusCode::CONFLICT, "in_use"),
        LibraryError::Unreadable(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed"),
        LibraryError::Io(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    let response = ApiError::new(status, code, message);
    match error {
        LibraryError::Stale { current } => response.with_details(serde_json::json!({ "revision": current })),
        _ => response,
    }
}

/// The definition as JSON with its revision as the `ETag`.
pub(crate) fn definition_response(stored: &Stored) -> Result<Response, ApiError> {
    revision_response(&stored.definition, stored.revision)
}

/// JSON derived from a saved revision, with the same revision token as its definition.
pub(super) fn revision_response(body: impl serde::Serialize, revision: u64) -> Result<Response, ApiError> {
    let mut response = Json(body).into_response();
    let etag = HeaderValue::from_str(&format!("\"rev-{revision}\""))
        .map_err(|e| ApiError::internal(e.to_string()))?;
    response.headers_mut().insert(header::ETAG, etag);
    Ok(response)
}

/// `GET /machines/{id}`: the definition as JSON.
pub async fn get_machine(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    definition_response(&state.library.read(&id).map_err(library_error)?)
}

/// `GET /machines/{id}/footprint`: the estimated outer size, for placing the machine in the workshop.
pub async fn get_footprint(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<bench_config::footprint::MachineFootprint>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    let stored = state.library.read(&id).map_err(library_error)?;
    Ok(Json(bench_config::footprint::footprint(&stored.definition)))
}

fn severity(severity: FindingSeverity) -> String {
    match severity {
        FindingSeverity::Error => "error",
        FindingSeverity::Warning => "warning",
        FindingSeverity::Info => "info",
    }
    .into()
}

fn rfc3339(time: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc_fields(time);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Which board file.
#[derive(Debug, Clone, Copy)]
pub(super) enum Which {
    Config,
    Simulation,
}

/// Parser diagnostics and module-support policy issues of a board file.
pub(super) fn file_diagnostics(which: Which, bytes: &[u8]) -> (Vec<FileDiagnostic>, Vec<FileDiagnostic>) {
    match which {
        Which::Config => {
            let doc = ConfigDocument::parse(bytes);
            let diagnostics = doc
                .diagnostics
                .iter()
                .map(|d| FileDiagnostic {
                    code: d.code.into(),
                    severity: severity(d.severity),
                    line: u32::try_from(d.line).unwrap_or(u32::MAX),
                    message: d.message.clone(),
                })
                .collect();
            let policy = check_module_policy(&doc)
                .into_iter()
                .map(|f| FileDiagnostic {
                    code: f.code.into(),
                    severity: "error".into(),
                    line: u32::try_from(f.line).unwrap_or(u32::MAX),
                    message: f.message,
                })
                .collect();
            (diagnostics, policy)
        }
        Which::Simulation => {
            let doc = SimulationDocument::parse(bytes);
            let diagnostics = doc
                .problems
                .iter()
                .map(|(line, message)| FileDiagnostic {
                    code: "simulation_ini_rejected".into(),
                    severity: "error".into(),
                    line: u32::try_from(*line).unwrap_or(u32::MAX),
                    message: message.clone(),
                })
                .collect();
            (diagnostics, Vec::new())
        }
    }
}

fn board_file(state: &Shared, board_id: &str, which: Which) -> Result<Response, ApiError> {
    let board = BoardId::parse(board_id).ok_or_else(|| ApiError::invalid_id(board_id))?;
    let base = state.config.data_dir.join("fleet").join(board.as_str());
    if !base.is_dir() {
        return Err(ApiError::not_found("board_not_found", format!("no board {board_id:?}")));
    }
    let (name, file) = match which {
        Which::Config => ("config.ini", BoardFile::ConfigIni),
        Which::Simulation => ("simulation.ini", BoardFile::SimulationIni),
    };
    let is_loaded_by_firmware = BoardAccess::open(state, board_id)?.is_loaded(file)?;
    let path = base.join("sd").join(name);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "config_missing",
                format!("{board_id} has no {name}"),
            ))
        }
        Err(e) => return Err(ApiError::internal(format!("{}: {e}", path.display()))),
    };
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let (diagnostics, module_policy) = file_diagnostics(which, &bytes);
    let etag = format!("sha256:{}", hex(&sha256(&bytes)));
    let view = BoardFileView {
        text: String::from_utf8_lossy(&bytes).into_owned(),
        etag: etag.clone(),
        modified_at: rfc3339(modified),
        size_bytes: bytes.len() as u64,
        diagnostics,
        module_policy,
        is_loaded_by_firmware,
    };
    let mut response = Json(view).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!("\"{etag}\"")) {
        response.headers_mut().insert(header::ETAG, value);
    }
    Ok(response)
}

/// `GET /boards/{board_id}/config`.
pub async fn board_config(
    State(state): State<Shared>,
    Path(board_id): Path<String>,
) -> Result<Response, ApiError> {
    board_file(&state, &board_id, Which::Config)
}

/// `GET /boards/{board_id}/simulation_ini`.
pub async fn board_simulation_ini(
    State(state): State<Shared>,
    Path(board_id): Path<String>,
) -> Result<Response, ApiError> {
    board_file(&state, &board_id, Which::Simulation)
}
