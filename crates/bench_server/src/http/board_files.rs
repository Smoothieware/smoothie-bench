//! Writing, generating, backing up and restoring a board's `config.ini` and `simulation.ini` (spec 06 section
//! 6.6.5, spec 08 8.2.1). Reading is in `definitions`.
use super::board_access::{BoardAccess, FILES};
use super::definition_writes::from_value;
use super::definitions::{file_diagnostics, Which};
use super::error::ApiError;
use super::Shared;
use axum::extract::{Path, Query, State};
use axum::Json;
use bench_config::check::api::{
    BackupEntry, BoardFileWrite, BoardFileWritten, GenerateRequest, GeneratedFile, RestoreRequest,
};
use bench_config::diff::unified_diff;
use bench_config::smoothie::{
    backup_key, generate_config, generate_simulation_ini, list_backups, restore_backup, utc_fields,
    BoardFile, WriteContext, WriteError, WriteReason,
};
use bench_types::api::ListPage;
use serde::Deserialize;

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
pub(super) fn write_failure(error: WriteError) -> ApiError {
    let status = axum::http::StatusCode::from_u16(error.status())
        .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    ApiError::new(status, error.code(), error.to_string())
}

/// The answer after `file` of the board changed.
fn written(access: &BoardAccess, file: BoardFile) -> Result<BoardFileWritten, ApiError> {
    let bytes = access.bytes(file)?.unwrap_or_default();
    let which = match file {
        BoardFile::ConfigIni => Which::Config,
        BoardFile::SimulationIni => Which::Simulation,
    };
    let (diagnostics, module_policy) = file_diagnostics(which, &bytes);
    Ok(BoardFileWritten {
        etag: access.etag(file)?.unwrap_or_default(),
        is_restart_required: !access.is_loaded(file)?,
        diagnostics,
        module_policy,
        compatibility: access.report(None, None)?,
    })
}

/// `simulation.ini` may only hold `[thermal]` (spec 13 section 13.6).
fn only_thermal(text: &str) -> Result<(), ApiError> {
    let other = text
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .find(|line| line.starts_with('[') && *line != "[thermal]");
    match other {
        None => Ok(()),
        Some(section) => Err(ApiError::validation(
            "/text",
            "section_not_allowed",
            format!("{section} is not allowed in simulation.ini"),
        )),
    }
}

fn put(
    state: &Shared,
    board_id: &str,
    file: BoardFile,
    body: &BoardFileWrite,
) -> Result<BoardFileWritten, ApiError> {
    let access = BoardAccess::open(state, board_id)?;
    if matches!(file, BoardFile::SimulationIni) {
        only_thermal(&body.text)?;
    }
    access.write(file, body.base_etag.as_deref(), body.text.as_bytes(), WriteReason::Editor, &[])?;
    written(&access, file)
}

/// `PUT /boards/{id}/config`.
pub async fn put_config(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<BoardFileWrite>,
) -> Result<Json<BoardFileWritten>, ApiError> {
    put(&state, &id, BoardFile::ConfigIni, &body).map(Json)
}

/// `PUT /boards/{id}/simulation_ini`.
pub async fn put_simulation_ini(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<BoardFileWrite>,
) -> Result<Json<BoardFileWritten>, ApiError> {
    put(&state, &id, BoardFile::SimulationIni, &body).map(Json)
}

/// Query of the generate routes.
#[derive(Debug, Deserialize)]
pub struct GenerateQuery {
    #[serde(default)]
    write: bool,
}

/// The generated text of `file` for the board.
pub(super) fn generated_text(
    access: &BoardAccess,
    file: BoardFile,
    definition: &bench_config::MachineDefinition,
) -> Result<String, ApiError> {
    match file {
        BoardFile::ConfigIni => generate_config(definition, &access.board)
            .map_err(|e| ApiError::validation("/definition", "cannot_generate", e.to_string())),
        BoardFile::SimulationIni => generate_simulation_ini(definition, &access.board).ok_or_else(|| {
            ApiError::validation("/definition", "no_heaters", "the machine has no heater on this board")
        }),
    }
}

fn generate(
    state: &Shared,
    board_id: &str,
    file: BoardFile,
    write: bool,
    body: GenerateRequest,
) -> Result<GeneratedFile, ApiError> {
    if body.variant.as_deref().is_some_and(|v| v != "minimal") {
        return Err(ApiError::validation("/variant", "unsupported", "only the minimal variant exists"));
    }
    let access = BoardAccess::open(state, board_id)?;
    let definition = match body.definition {
        Some(value) => from_value(value)?,
        None => access.definition()?.definition,
    };
    let text = generated_text(&access, file, &definition)?;
    let current = access.bytes(file)?.unwrap_or_default();
    let diff = unified_diff(file.file_name(), &String::from_utf8_lossy(&current), &text);
    let written = if write {
        access.write(file, body.base_etag.as_deref(), text.as_bytes(), WriteReason::Generate, &[])?;
        Some(written(&access, file)?)
    } else {
        None
    };
    Ok(GeneratedFile { text, unified_diff_against_current: diff, written })
}

/// `POST /boards/{id}/config/generate`.
pub async fn generate_config_route(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<GenerateQuery>,
    Json(body): Json<GenerateRequest>,
) -> Result<Json<GeneratedFile>, ApiError> {
    generate(&state, &id, BoardFile::ConfigIni, query.write, body).map(Json)
}

/// `POST /boards/{id}/simulation_ini/generate`.
pub async fn generate_simulation_route(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<GenerateQuery>,
    Json(body): Json<GenerateRequest>,
) -> Result<Json<GeneratedFile>, ApiError> {
    generate(&state, &id, BoardFile::SimulationIni, query.write, body).map(Json)
}

/// `GET /boards/{id}/config/backups`.
pub async fn backups(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<ListPage<BackupEntry>>, ApiError> {
    let access = BoardAccess::open(&state, &id)?;
    let mut items = Vec::new();
    for file in FILES {
        for name in list_backups(&access.folder, file) {
            let path = access.folder.sd.join(&name);
            let meta = std::fs::metadata(&path)
                .map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
            let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            let (y, mo, d, h, mi, s) = utc_fields(modified);
            items.push(BackupEntry {
                file: file.file_name().to_owned(),
                name,
                size_bytes: meta.len(),
                created_at: format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"),
            });
        }
    }
    Ok(Json(ListPage { items, next_cursor: None }))
}

/// `POST /boards/{id}/config/restore`: the backup's name says which file it restores.
pub async fn restore(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<RestoreRequest>,
) -> Result<Json<BoardFileWritten>, ApiError> {
    let access = BoardAccess::open(&state, &id)?;
    let unknown = || ApiError::not_found("not_found", format!("no backup {:?}", body.name));
    let file = FILES.into_iter().find(|f| backup_key(*f, &body.name).is_some()).ok_or_else(unknown)?;
    if !list_backups(&access.folder, file).contains(&body.name) {
        return Err(unknown());
    }
    let base = access.checked_base(file, body.base_etag.as_deref())?;
    restore_backup(&access.folder, file, &body.name, base, WriteContext::now()).map_err(write_failure)?;
    written(&access, file).map(Json)
}
