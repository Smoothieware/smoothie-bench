//! Machine templates (spec 06 section 6.12): the built-in ones and the user's, and saving a machine as one.
use super::definitions::{kinematics, library_error, word};
use super::error::ApiError;
use super::Shared;
use crate::definition_library::is_valid_id;
use crate::user_templates;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_config::definition::CameraDefinition;
use bench_config::footprint::footprint;
use bench_config::{machine_template, MachineDefinition, MACHINE_TEMPLATES};
use bench_types::api::{ListPage, SaveAsTemplateRequest, TemplateSummary};
use bench_wire::ipc::RenderInput;
use std::hash::{Hash, Hasher};

fn summary(id: &str, def: &MachineDefinition, tags: Vec<String>, is_user: bool) -> TemplateSummary {
    TemplateSummary {
        template_id: id.to_owned(),
        name: def.name.clone(),
        description: def.description.clone(),
        kinematics: kinematics(def),
        axes: def.axes.iter().map(|a| a.axis_id.0.to_string()).collect(),
        processes: def.processes.iter().filter_map(|p| word(&p.process)).collect(),
        tags,
        is_user,
    }
}

/// The definition of a built-in or user template.
pub(crate) fn definition(state: &Shared, id: &str) -> Result<MachineDefinition, ApiError> {
    if let Some(template) = machine_template(id) {
        return template.definition().map_err(|e| ApiError::internal(format!("{id}: {e}")));
    }
    user_templates::read(&state.config.data_dir, id)
        .map(|t| t.definition)
        .ok_or_else(|| ApiError::not_found("template_not_found", format!("no template {id:?}")))
}

/// `GET /machines/templates`: built-in templates first.
pub async fn list(State(state): State<Shared>) -> Result<Json<ListPage<TemplateSummary>>, ApiError> {
    let mut items = MACHINE_TEMPLATES
        .iter()
        .map(|t| {
            let def = definition(&state, t.template_id)?;
            Ok(summary(t.template_id, &def, Vec::new(), false))
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    items.extend(
        user_templates::list(&state.config.data_dir)
            .into_iter()
            .map(|t| summary(t.definition.machine_id.as_str(), &t.definition, t.tags.clone(), true)),
    );
    Ok(Json(ListPage { items, next_cursor: None }))
}

/// `POST /machines/{id}/save_as_template`.
pub async fn save(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<SaveAsTemplateRequest>,
) -> Result<(StatusCode, Json<TemplateSummary>), ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    if !is_valid_id(&request.template_id) {
        return Err(ApiError::invalid_id(&request.template_id));
    }
    if request.name.trim().is_empty() {
        return Err(ApiError::validation("/name", "required", "a name is required"));
    }
    let source = state.library.read(&id).map_err(library_error)?.definition;
    let dir = &state.config.data_dir;
    user_templates::create(dir, source, &request.template_id, request.name, &request.tags)
        .map_err(library_error)?;
    let def = definition(&state, &request.template_id)?;
    Ok((StatusCode::CREATED, Json(summary(&request.template_id, &def, request.tags, true))))
}

/// `GET /machines/templates/{template_id}/thumbnail.png`: rendered at the first request, then cached until the
/// template's definition changes. Without a renderer it answers `render_unavailable`.
pub async fn thumbnail(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let machine = definition(&state, &id)?;
    let json = serde_json::to_string(&machine).map_err(|error| ApiError::internal(error.to_string()))?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&json, env!("CARGO_PKG_VERSION")).hash(&mut hasher);
    // A template ID that resolved above is a library ID, so it is safe as a file name.
    let directory = state.config.data_dir.join("cache").join("thumbnails");
    let path = directory.join(format!("{id}.{:016x}.png", hasher.finish()));
    if let Ok(bytes) = tokio::fs::read(&path).await {
        return Ok(png(bytes));
    }
    let camera = serde_json::to_string(&thumbnail_camera(&machine)?)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let input = RenderInput {
        data_dir: state.config.data_dir.clone(),
        tool: None,
        definition: json,
        camera: Some(camera),
        camera_offset: None,
        material_colors: std::collections::BTreeMap::new(),
        sim_time_us: 0,
        joint_values: Vec::new(),
        workpiece: None,
        outputs: vec!["render.png".to_owned()],
        quality: 85,
        depth_range_mm: None,
        full_resolution: false,
        target_pixels: 1.0,
    };
    let bytes = super::cameras::enqueue(&state, input, None).await?.bytes.to_vec();
    // A failed cache write only costs a new render next time.
    if tokio::fs::create_dir_all(&directory).await.is_ok() {
        let partial = path.with_extension("partial");
        if tokio::fs::write(&partial, &bytes).await.is_ok() {
            let _ = tokio::fs::rename(&partial, &path).await;
        }
    }
    Ok(png(bytes))
}

fn png(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "image/png")], bytes).into_response()
}

/// A fixed isometric view framing the machine's linear travel.
fn thumbnail_camera(machine: &MachineDefinition) -> Result<CameraDefinition, ApiError> {
    let size = footprint(machine).size_mm;
    let reach = size.into_iter().fold(100.0_f64, f64::max);
    let centre = ['x', 'y', 'z'].map(|letter| {
        machine
            .axes
            .iter()
            .find(|axis| axis.axis_id.0.eq_ignore_ascii_case(&letter))
            .map_or(0.0, |axis| f64::midpoint(axis.min, axis.max))
    });
    serde_json::from_value(serde_json::json!({
        "id": "thumbnail",
        "name": "Thumbnail",
        "mount": {
            "kind": "orbit", "target_mm": centre, "distance_mm": reach * 2.2,
            "azimuth_deg": -60.0, "elevation_deg": 30.0
        },
        "lens": { "kind": "pinhole", "fov_vertical_deg": 35.0, "near_mm": 1.0, "far_mm": reach * 10.0 },
        "image": { "width": 320, "height": 240 }
    }))
    .map_err(|error| ApiError::internal(format!("thumbnail camera: {error}")))
}
