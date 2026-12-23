//! Meshes, bundles and import of machines (spec 06 section 6.12).
use super::board_access::BoardAccess;
use super::definition_writes::{check, from_value, require_valid};
use super::definitions::library_error;
use super::error::ApiError;
use super::Shared;
use crate::definition_bundle::{self as bundle, Bundle, BundleError};
use crate::definition_library::is_valid_id;
use crate::user_materials::MaterialError;
use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use bench_config::machine_api::{
    ImportEntry, ImportKind, ImportPreview, MachineImport, MachineSchema, MeshUpload, SlotLayout,
    SlotLayoutRequest,
};
use bench_config::machine_schema::machine_schema;
use bench_config::slot_layout::suggest_slot_layout;
use bench_config::smoothie::BoardFile;
use bench_config::{parse_definition, MachineDefinition, ToolLibrary};
use bench_workpiece::materials::{MaterialFile, MaterialTable};
use serde::Deserialize;

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
fn refused(error: BundleError) -> ApiError {
    match error {
        BundleError::Invalid(why) => ApiError::validation("/", "invalid", why),
        BundleError::Io(why) => ApiError::internal(why),
    }
}

fn stored(state: &Shared, id: &str) -> Result<MachineDefinition, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::invalid_id(id));
    }
    Ok(state.library.read(id).map_err(library_error)?.definition)
}

/// `GET /machines/schema`.
pub async fn schema() -> Json<MachineSchema> {
    Json(machine_schema())
}

/// `POST /machines/suggest_slot_layout`.
pub async fn slot_layout(Json(request): Json<SlotLayoutRequest>) -> Result<Json<SlotLayout>, ApiError> {
    suggest_slot_layout(&request.definition, request.changer_kind, request.slot_count)
        .map(Json)
        .map_err(|e| ApiError::validation("/slot_count", "layout", e.to_string()))
}

/// `POST /machines/{id}/meshes`.
pub async fn upload_mesh(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<MeshUpload>), ApiError> {
    stored(&state, &id)?;
    let (mesh_id, path) = bundle::store_mesh(&state.config.data_dir, &id, &body).map_err(refused)?;
    Ok((StatusCode::CREATED, Json(MeshUpload { mesh_id, path })))
}

/// `GET /machines/{id}/meshes/{mesh_id}`.
pub async fn mesh(
    State(state): State<Shared>,
    Path((id, mesh_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let bytes = bundle::read_mesh(&state.config.data_dir, &id, &mesh_id)
        .ok_or_else(|| ApiError::not_found("not_found", format!("no mesh `{mesh_id}`")))?;
    Ok(([(header::CONTENT_TYPE, "model/gltf-binary")], bytes))
}

/// Query of the bundle download.
#[derive(Debug, Deserialize)]
pub struct BundleQuery {
    board_id: Option<String>,
}

/// `GET /machines/{id}/bundle`.
pub async fn export(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<BundleQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let definition = stored(&state, &id)?;
    let mut extra = Vec::new();
    if let Some(board_id) = query.board_id {
        let access = BoardAccess::open(&state, &board_id)?;
        if access.definition()?.definition.machine_id != definition.machine_id {
            return Err(ApiError::validation("/board_id", "invalid", "board belongs to another machine"));
        }
        for (name, file) in
            [("config.ini", BoardFile::ConfigIni), ("simulation.ini", BoardFile::SimulationIni)]
        {
            if let Some(bytes) = access.bytes(file)? {
                extra.push((name, bytes));
            }
        }
    }
    let bytes = bundle::export(&state.config.data_dir, &definition, &extra).map_err(refused)?;
    let disposition = format!("attachment; filename=\"{id}.zip\"");
    Ok((
        [(header::CONTENT_TYPE, "application/zip".to_owned()), (header::CONTENT_DISPOSITION, disposition)],
        bytes,
    ))
}

/// The tools and materials of a bundle that do not exist yet.
fn install_libraries(
    state: &Shared,
    carried: &Bundle,
    created: &mut Vec<ImportEntry>,
    collisions: &mut Vec<ImportEntry>,
) -> Result<(), ApiError> {
    let data_dir = &state.config.data_dir;
    let known = ToolLibrary::with_user(data_dir).map_err(ApiError::internal)?;
    let new: Vec<_> = carried
        .tools
        .tool
        .iter()
        .filter(|tool| match known.get(&tool.id) {
            Some(existing) => {
                if existing != *tool {
                    let id = tool.id.as_str().to_owned();
                    collisions.push(ImportEntry { kind: ImportKind::Tool, id });
                }
                false
            }
            None => true,
        })
        .cloned()
        .collect();
    let (imported, _) = state
        .tools
        .import(data_dir, new)
        .map_err(|e| ApiError::validation("/tools", "invalid", e.to_string()))?;
    created
        .extend(imported.iter().map(|id| ImportEntry { kind: ImportKind::Tool, id: id.as_str().to_owned() }));
    let internal = |e: bench_workpiece::WorkpieceError| ApiError::internal(e.to_string());
    let builtin = MaterialTable::builtin();
    let user = MaterialFile::read(data_dir).map_err(internal)?;
    for material in &carried.materials.material {
        let entry = ImportEntry { kind: ImportKind::Material, id: material.name.clone() };
        let existing = user.material.iter().find(|m| m.name == material.name && !m.deleted);
        if builtin.entries.iter().any(|m| m.name == material.name) {
            collisions.push(entry);
        } else if let Some(existing) = existing {
            if existing != material {
                collisions.push(entry);
            }
        } else {
            state.materials.put(data_dir, material.clone()).map_err(|e| match e {
                MaterialError::Io(why) => ApiError::internal(why),
                other => ApiError::validation("/materials", "invalid", other.to_string()),
            })?;
            created.push(entry);
        }
    }
    Ok(())
}

/// A definition from an uploaded TOML or JSON text.
fn parse_upload(text: &str) -> Result<MachineDefinition, ApiError> {
    if text.trim_start().starts_with('{') {
        let value =
            serde_json::from_str(text).map_err(|e| ApiError::validation("/file", "json", e.to_string()))?;
        from_value(value)
    } else {
        parse_definition(text).map_err(|e| ApiError::validation("/file", "toml", e.to_string()))
    }
}

/// Query of the import routes.
#[derive(Debug, Deserialize)]
pub struct ImportQuery {
    /// Import under this id instead of the file's.
    machine_id: Option<String>,
    /// Replace an existing machine of the same id.
    #[serde(default)]
    replace: bool,
}

/// The bundle and definition of a multipart field `file` holding TOML, JSON or a bundle zip.
async fn uploaded(
    mut form: Multipart,
    machine_id: Option<String>,
) -> Result<(Bundle, MachineDefinition), ApiError> {
    let broken = |e: axum::extract::multipart::MultipartError| {
        ApiError::validation("/file", "multipart", e.to_string())
    };
    let mut upload = None;
    while let Some(field) = form.next_field().await.map_err(broken)? {
        if field.name() == Some("file") {
            upload = Some(field.bytes().await.map_err(broken)?);
        }
    }
    let upload = upload.ok_or_else(|| ApiError::validation("/file", "required", "no `file` field"))?;
    let carried = if upload.starts_with(b"PK") {
        bundle::unpack(&upload).map_err(refused)?
    } else {
        let machine = String::from_utf8(upload.to_vec())
            .map_err(|e| ApiError::validation("/file", "utf8", e.to_string()))?;
        Bundle { machine, ..Bundle::default() }
    };
    let mut definition = parse_upload(&carried.machine)?;
    if let Some(id) = machine_id {
        if !is_valid_id(&id) {
            return Err(ApiError::invalid_id(&id));
        }
        let mut value = serde_json::to_value(&definition).map_err(|e| ApiError::internal(e.to_string()))?;
        value["machine_id"] = id.into();
        definition = from_value(value)?;
    }
    Ok((carried, definition))
}

/// `POST /machines/import/preview`.
pub async fn preview(
    State(state): State<Shared>,
    Query(query): Query<ImportQuery>,
    form: Multipart,
) -> Result<Json<ImportPreview>, ApiError> {
    let (carried, definition) = uploaded(form, query.machine_id).await?;
    let machine_id = definition.machine_id.as_str().to_owned();
    let entry = |kind, id: &str| ImportEntry { kind, id: id.to_owned() };
    let entries = (carried.tools.tool.iter().map(|t| entry(ImportKind::Tool, t.id.as_str())))
        .chain(carried.materials.material.iter().map(|m| entry(ImportKind::Material, &m.name)))
        .chain(carried.meshes.iter().map(|(path, _)| entry(ImportKind::Mesh, path)))
        .collect();
    let found = check(&state, &definition);
    Ok(Json(ImportPreview {
        exists: state.library.read(&machine_id).is_ok(),
        name: definition.name.clone(),
        machine_id,
        errors: found.errors,
        warnings: found.warnings,
        carried: entries,
    }))
}

/// `POST /machines/import`: an existing machine is replaced only with `replace=true`.
pub async fn import(
    State(state): State<Shared>,
    Query(query): Query<ImportQuery>,
    form: Multipart,
) -> Result<(StatusCode, Json<MachineImport>), ApiError> {
    let (carried, definition) = uploaded(form, query.machine_id).await?;
    let machine_id = definition.machine_id.as_str().to_owned();
    // Refused before anything is written.
    let current = state.library.read(&machine_id).ok();
    if current.is_some() && !query.replace {
        let message = format!("a machine `{machine_id}` exists");
        return Err(ApiError::new(StatusCode::CONFLICT, "id_taken", message));
    }
    require_valid(&state, &definition)?;
    let (mut created, mut collisions) = (Vec::new(), Vec::new());
    install_libraries(&state, &carried, &mut created, &mut collisions)?;
    bundle::install_meshes(&state.config.data_dir, &carried.meshes, &mut created, &mut collisions)
        .map_err(refused)?;
    match current {
        Some(stored) => state.library.replace(&definition, stored.revision),
        None => state.library.create(&definition, None),
    }
    .map_err(library_error)?;
    Ok((StatusCode::CREATED, Json(MachineImport { machine_id, created, collisions })))
}
