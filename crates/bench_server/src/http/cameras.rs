//! Machine-scoped camera configuration and renderer outputs.
use super::definitions::library_error;
use super::error::ApiError;
use super::session::SessionHandle;
use super::Shared;
use crate::definition_library::{is_valid_id, DefinitionReadCache, Stored};
use crate::supervise::{RenderFailure, RenderJob, RenderResult};
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use bench_config::definition::{CameraDefinition, Lens, LightingOverride, SensorEffect, Transform};
use bench_config::MachineDefinition;
use bench_types::resolution::{
    PinRequest, ResolutionCommand, ResolutionMode, ViewCamera, ViewHint, ViewportPx,
};
use bench_types::snapshot::Snapshot;
use bench_wire::ipc::{RenderInput, SimQuery};
use bench_workpiece::materials::MaterialTable;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
mod part;
use part::submit;
pub(super) use part::{enqueue, image, preview, render_post, scene};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const PART_BOUNDARY: &str = "smoothie-bench-camera-frame";

type CameraEdits = BTreeMap<String, Option<CameraDefinition>>;

struct CaptureDefinition {
    key: (u32, Option<u64>),
    machine: MachineDefinition,
    json: String,
}

#[derive(Default)]
pub(super) struct CameraState {
    edits: Mutex<BTreeMap<String, CameraEdits>>,
    definitions: Mutex<BTreeMap<String, Arc<CaptureDefinition>>>,
    last_view: Mutex<BTreeMap<(String, String), Instant>>,
    view_sequence: AtomicU64,
}

fn read_machine(state: &Shared, id: &str) -> Result<Stored, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::invalid_id(id));
    }
    state.library.read(id).map_err(library_error)
}

fn list_cameras(state: &Shared, machine: &str) -> Result<Vec<CameraDefinition>, ApiError> {
    let stored = read_machine(state, machine)?;
    let mut list: BTreeMap<_, _> =
        stored.definition.cameras.into_iter().map(|camera| (camera.id.as_str().to_owned(), camera)).collect();
    let edits = state.camera_state.edits.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(machine_edits) = edits.get(machine) {
        for (id, camera) in machine_edits {
            if let Some(camera) = camera {
                list.insert(id.clone(), camera.clone());
            } else {
                list.remove(id);
            }
        }
    }
    Ok(list.into_values().collect())
}

fn find_camera(state: &Shared, machine: &str, id: &str) -> Result<CameraDefinition, ApiError> {
    let definition = read_machine(state, machine)?;
    camera_from_definition(state, machine, id, &definition.definition)
}

fn camera_from_definition(
    state: &Shared,
    machine: &str,
    id: &str,
    definition: &MachineDefinition,
) -> Result<CameraDefinition, ApiError> {
    let edits = state.camera_state.edits.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let camera = match edits.get(machine).and_then(|cameras| cameras.get(id)) {
        Some(edited) => edited.as_ref(),
        None => definition.cameras.iter().find(|camera| camera.id.as_str() == id),
    };
    camera
        .cloned()
        .ok_or_else(|| ApiError::not_found("camera_not_found", format!("camera {id:?} does not exist")))
}

pub(super) async fn list(
    State(state): State<Shared>,
    Path(machine): Path<String>,
) -> Result<Json<Vec<CameraDefinition>>, ApiError> {
    Ok(Json(list_cameras(&state, &machine)?))
}

pub(super) async fn get(
    State(state): State<Shared>,
    Path((machine, id)): Path<(String, String)>,
) -> Result<Json<CameraDefinition>, ApiError> {
    Ok(Json(find_camera(&state, &machine, &id)?))
}

#[derive(Default, Deserialize)]
pub(super) struct Persist {
    #[serde(default)]
    persist: bool,
}

fn validate_camera(camera: &CameraDefinition, machine: &MachineDefinition) -> Result<(), ApiError> {
    if !is_valid_id(camera.id.as_str()) {
        return Err(ApiError::invalid_id(camera.id.as_str()));
    }
    bench_config::validate::check_camera(camera, machine, "")
        .into_iter()
        .next()
        .map_or(Ok(()), |finding| Err(ApiError::validation(&finding.path, &finding.code, &finding.message)))
}

fn edit(
    state: &Shared,
    machine: &str,
    id: &str,
    next: Option<&CameraDefinition>,
    create: bool,
    persist: bool,
) -> Result<(), ApiError> {
    let mut stored = read_machine(state, machine)?;
    if let Some(camera) = next {
        validate_camera(camera, &stored.definition)?;
        if camera.id.as_str() != id {
            return Err(ApiError::validation("/id", "immutable", "camera id cannot change"));
        }
    }
    let mut edits = state.camera_state.edits.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let machine_edits = edits.entry(machine.into()).or_default();
    let saved = stored.definition.cameras.iter().position(|camera| camera.id.as_str() == id);
    let exists = machine_edits.get(id).map_or(saved.is_some(), Option::is_some);
    if create && exists {
        return Err(ApiError::new(StatusCode::CONFLICT, "id_taken", format!("camera {id:?} already exists")));
    }
    if !create && !exists {
        return Err(ApiError::not_found("camera_not_found", format!("camera {id:?} does not exist")));
    }
    if persist {
        if let Some(index) = saved {
            stored.definition.cameras.remove(index);
        }
        if let Some(camera) = next {
            stored.definition.cameras.push(camera.clone());
        }
        super::definition_writes::require_valid(state, &stored.definition)?;
        state.library.replace(&stored.definition, stored.revision).map_err(library_error)?;
        machine_edits.remove(id);
    } else {
        machine_edits.insert(id.into(), next.cloned());
    }
    Ok(())
}

pub(super) async fn create(
    State(state): State<Shared>,
    Path(machine): Path<String>,
    Query(persist): Query<Persist>,
    Json(camera): Json<CameraDefinition>,
) -> Result<impl IntoResponse, ApiError> {
    edit(&state, &machine, camera.id.as_str(), Some(&camera), true, persist.persist)?;
    Ok((StatusCode::CREATED, Json(camera)))
}

pub(super) async fn replace(
    State(state): State<Shared>,
    Path((machine, id)): Path<(String, String)>,
    Query(persist): Query<Persist>,
    Json(camera): Json<CameraDefinition>,
) -> Result<Json<CameraDefinition>, ApiError> {
    edit(&state, &machine, &id, Some(&camera), false, persist.persist)?;
    Ok(Json(camera))
}

pub(super) async fn delete(
    State(state): State<Shared>,
    Path((machine, id)): Path<(String, String)>,
    Query(persist): Query<Persist>,
) -> Result<StatusCode, ApiError> {
    edit(&state, &machine, &id, None, false, persist.persist)?;
    Ok(StatusCode::NO_CONTENT)
}

fn active_session(state: &Shared, machine: &str) -> Result<SessionHandle, ApiError> {
    state
        .sessions
        .list()
        .into_iter()
        .filter(|session| session.machine_id == machine)
        .min_by(|a, b| a.is_replay.cmp(&b.is_replay).then_with(|| a.id.cmp(&b.id)))
        .ok_or_else(|| {
            ApiError::new(StatusCode::CONFLICT, "session_state_conflict", "machine has no active session")
        })
}

async fn active_definition(
    state: &Shared,
    session: &SessionHandle,
    snapshot: &Snapshot,
) -> Result<Arc<CaptureDefinition>, ApiError> {
    let cache = &state.camera_state.definitions;
    let key = (snapshot.generation, snapshot.session.machine_revision);
    if let Some(definition) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&session.id)
    {
        if definition.key == key {
            return Ok(Arc::clone(definition));
        }
    }
    let definition = if let Ok(stored) = state.library.read(&session.machine_id) {
        if Some(stored.revision) == key.1 && !session.is_replay {
            stored.definition
        } else {
            simulator_definition(session).await?
        }
    } else {
        simulator_definition(session).await?
    };
    let latest = session
        .latest()
        .ok_or_else(|| ApiError::simulator_unavailable("session no longer has a snapshot"))?;
    if (latest.generation, latest.session.machine_revision) != key {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "session_state_conflict",
            "machine definition changed during camera capture",
        ));
    }
    let json = serde_json::to_string(&definition).map_err(|error| ApiError::internal(error.to_string()))?;
    let definition = Arc::new(CaptureDefinition { key, machine: definition, json });
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(session.id.clone(), Arc::clone(&definition));
    Ok(definition)
}

async fn simulator_definition(session: &SessionHandle) -> Result<MachineDefinition, ApiError> {
    let json = super::machine::query_sim(session, SimQuery::MachineDefinition).await?;
    serde_json::from_str(&json).map_err(|error| ApiError::internal(error.to_string()))
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImageQuery {
    quality: Option<u8>,
    near: Option<f32>,
    far: Option<f32>,
    size: Option<String>,
    fps: Option<u8>,
    resolution: Option<String>,
    timeout_ms: Option<u64>,
    #[serde(skip)]
    pose_offset: Option<Transform>,
    #[serde(skip)]
    material_colors: BTreeMap<u8, [u8; 3]>,
}

impl ImageQuery {
    fn validate(&self) -> Result<(), ApiError> {
        if self.quality.is_some_and(|quality| !(1..=100).contains(&quality))
            || self.fps.is_some_and(|fps| !(1..=30).contains(&fps))
            || self.resolution.as_deref().is_some_and(|mode| !matches!(mode, "now" | "wait" | "full"))
        {
            return Err(invalid_query("quality must be 1..100, fps 1..30 and resolution now, wait or full"));
        }
        if self.timeout_ms.is_some_and(|ms| ms > 10_000) {
            return Err(invalid_query("timeout_ms must be no greater than 10000"));
        }
        if let Some(offset) = self.pose_offset {
            if offset.translation.iter().chain(&offset.rotation_euler_deg).any(|value| !value.is_finite()) {
                return Err(invalid_query("camera pose adjustment must be finite"));
            }
        }
        Ok(())
    }

    fn depth_range(&self, camera: Option<&CameraDefinition>) -> Result<[f32; 2], ApiError> {
        let [near, far] = camera.map_or([1.0, 5000.0], |camera| camera.lens.planes_mm());
        let near = self.near.unwrap_or(near as f32);
        let far = self.far.unwrap_or(far as f32);
        if !near.is_finite() || !far.is_finite() || near < 0.0 || far <= near {
            return Err(invalid_query("depth range must be finite, non-negative and increasing"));
        }
        Ok([near, far])
    }

    fn size_override(&self, camera: &mut CameraDefinition) -> Result<(), ApiError> {
        let Some(size) = self.size.as_deref() else { return Ok(()) };
        let (width, height) =
            size.split_once('x').ok_or_else(|| invalid_query("size must be WIDTHxHEIGHT in pixels"))?;
        let width = width.parse().map_err(|_| invalid_query("invalid image width"))?;
        let height = height.parse().map_err(|_| invalid_query("invalid image height"))?;
        check_image_size(width, height)?;
        resize(camera, width, height);
        Ok(())
    }
}

fn resize(camera: &mut CameraDefinition, width: u32, height: u32) {
    if let Lens::Pinhole { intrinsics: Some(k), .. } = &mut camera.lens {
        let x_scale = f64::from(width) / f64::from(camera.image.width);
        let y_scale = f64::from(height) / f64::from(camera.image.height);
        k.fx *= x_scale;
        k.cx *= x_scale;
        k.skew *= x_scale;
        k.fy *= y_scale;
        k.cy *= y_scale;
    }
    camera.image.width = width;
    camera.image.height = height;
}

/// Largest image side, pixels (spec 10 section 10.3).
const MAX_IMAGE_SIDE: u32 = 4096;
/// Hard cap on pixels per image (spec 10 section 10.18).
const MAX_IMAGE_PIXELS: u64 = 16_777_216;

/// Refuses an image size before it reaches the renderer: `400 invalid_query` (spec 10 section 10.16).
fn check_image_size(width: u32, height: u32) -> Result<(), ApiError> {
    if !(16..=MAX_IMAGE_SIDE).contains(&width)
        || !(16..=MAX_IMAGE_SIDE).contains(&height)
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(invalid_query(&format!(
            "image size {width}x{height} is outside 16 to {MAX_IMAGE_SIDE} pixels per side and {MAX_IMAGE_PIXELS} pixels in all"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod size_cap_tests {
    use super::check_image_size;

    #[test]
    fn image_sizes_outside_the_cap_are_refused() {
        assert!(check_image_size(16, 16).is_ok());
        assert!(check_image_size(4096, 4096).is_ok());
        for (width, height) in [(15, 100), (100, 15), (4097, 100), (100, 4097), (0, 0), (u32::MAX, 16)] {
            let error = check_image_size(width, height).unwrap_err();
            assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST, "{width}x{height}");
            assert_eq!(error.code, "invalid_query");
        }
    }
}

fn invalid_query(message: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "invalid_query", message)
}

fn render_error(error: RenderFailure) -> ApiError {
    match error {
        RenderFailure::Restarting => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "render_restarting",
            "renderer is starting or restarting",
        ),
        RenderFailure::Unavailable => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "render_unavailable", "renderer is offline")
        }
        RenderFailure::DeviceLost => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "device_lost", "camera device lost during capture")
        }
        RenderFailure::QueueFull => {
            ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", "renderer queue is full")
        }
        RenderFailure::Expired => ApiError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "render_timeout",
            "camera request exceeded its deadline",
        ),
        RenderFailure::Workpiece(reason) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "workpiece_unavailable", reason)
        }
        RenderFailure::Failed(reason) if reason.starts_with("workpiece ") => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "workpiece_unavailable", reason)
        }
        RenderFailure::Failed(reason)
            if reason.starts_with("lens distortion ")
                || reason.starts_with("overscan and supersampling ") =>
        {
            invalid_query(&reason)
        }
        RenderFailure::Failed(reason) => ApiError::internal(reason),
    }
}

async fn capture(
    state: &Shared,
    machine: &str,
    camera: Option<CameraDefinition>,
    kinds: &[&str],
    query: &ImageQuery,
) -> Result<(RenderResult, Arc<Snapshot>), ApiError> {
    query.validate()?;
    let session = active_session(state, machine)?;
    let mut snapshots = session.snapshots.clone();
    let mut snapshot = session
        .latest()
        .ok_or_else(|| ApiError::simulator_unavailable("the simulator has no published snapshot"))?;
    let definition = active_definition(state, &session, &snapshot).await?;
    let camera = camera
        .map(|mut camera| {
            query.size_override(&mut camera)?;
            validate_camera(&camera, &definition.machine)?;
            if !camera.enabled && kinds.iter().any(|kind| *kind != "info") {
                return Err(ApiError::new(StatusCode::CONFLICT, "camera_disabled", "camera is disabled"));
            }
            Ok::<_, ApiError>(camera)
        })
        .transpose()?;
    let depth_range = query.depth_range(camera.as_ref())?;
    let camera_json = camera
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let wait = query.resolution.as_deref() != Some("now");
    let full = query.resolution.as_deref() == Some("full");
    let refinement_deadline = Instant::now() + Duration::from_millis(query.timeout_ms.unwrap_or(2000));
    let (generation, revision) = (snapshot.generation, snapshot.session.machine_revision);
    loop {
        let machine_state = snapshot.machine.as_ref().ok_or_else(|| {
            ApiError::new(StatusCode::CONFLICT, "session_state_conflict", "no active machine definition")
        })?;
        let input = RenderInput {
            data_dir: state.config.data_dir.clone(),
            tool: machine_state.pose_valid.then(|| machine_state.tool.clone()),
            definition: definition.json.clone(),
            camera: camera_json.clone(),
            camera_offset: query.pose_offset.map(|offset| [offset.translation, offset.rotation_euler_deg]),
            material_colors: query.material_colors.clone(),
            sim_time_us: snapshot.sim_time_us,
            joint_values: machine_state.joint_values.clone(),
            workpiece: snapshot.workpiece.clone(),
            outputs: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
            quality: query.quality.unwrap_or(85),
            depth_range_mm: Some(depth_range),
            full_resolution: full,
            target_pixels: snapshot
                .resolution
                .as_ref()
                .map_or(1.0, |stats| stats.policy.target_pixels_per_cell),
        };
        let result = submit(state, &session, input).await?;
        let Some(piece) = &result.output.workpiece else {
            return Ok((result, snapshot));
        };
        if let Some(camera) = camera.as_ref().filter(|_| {
            snapshot.workpiece.as_ref().is_some_and(|piece| piece.mode == ResolutionMode::Optimized.as_str())
        }) {
            submit_interest(state, &session, &result, camera.id.as_str(), full);
        }
        if !wait || piece.resolution_complete || Instant::now() >= refinement_deadline {
            return Ok((result, snapshot));
        }
        let Some(next) = wait_for_refinement(&mut snapshots, &snapshot, refinement_deadline).await else {
            return Ok((result, snapshot));
        };
        if (next.generation, next.session.machine_revision) != (generation, revision) {
            return Ok((result, snapshot));
        }
        snapshot = next;
    }
}

async fn wait_for_refinement(
    snapshots: &mut tokio::sync::watch::Receiver<Option<Arc<Snapshot>>>,
    prior: &Snapshot,
    deadline: Instant,
) -> Option<Arc<Snapshot>> {
    let count = prior.resolution.as_ref().map(|stats| stats.refine_counts[0]);
    let changed = snapshots.wait_for(|candidate| {
        candidate.as_ref().is_some_and(|snapshot| {
            snapshot.snapshot_id != prior.snapshot_id
                && (snapshot.resolution.as_ref().map(|stats| stats.refine_counts[0]) != count
                    || snapshot.generation != prior.generation
                    || snapshot.workpiece.as_ref().map(|piece| piece.epoch)
                        != prior.workpiece.as_ref().map(|piece| piece.epoch))
        })
    });
    tokio::time::timeout_at(deadline.into(), changed).await.ok()?.ok()?.clone()
}

fn submit_interest(state: &Shared, session: &SessionHandle, result: &RenderResult, id: &str, full: bool) {
    use bench_types::snapshot::ControlCommand;
    let Some(view) = &result.output.view else { return };
    let now = Instant::now();
    let client = format!("camera:{id}");
    let key = (session.id.clone(), if full { format!("{client}:full") } else { client.clone() });
    {
        let mut last = state.camera_state.last_view.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        last.retain(|_, seen| now.saturating_duration_since(*seen) < Duration::from_secs(30));
        if last.get(&key).is_some_and(|previous| now.duration_since(*previous) < Duration::from_millis(100)) {
            return;
        }
        last.insert(key, now);
    }
    let [width, height] = view.size;
    let hint = ViewHint {
        client_id: client,
        frame: "part".into(),
        camera: if let Some(height_mm) = view.height_mm {
            ViewCamera::Orthographic { position: view.position, target: view.target, up: view.up, height_mm }
        } else if let Some(fov_y_deg) = view.fov_deg {
            ViewCamera::Perspective { position: view.position, target: view.target, up: view.up, fov_y_deg }
        } else {
            return;
        },
        viewport_px: ViewportPx { width, height },
        focus_point: None,
        seq: state.camera_state.view_sequence.fetch_add(1, Ordering::Relaxed) + 1,
    };
    if hint.check().is_ok() {
        if let Ok(json) = serde_json::to_string(&ResolutionCommand::ViewHint { hint }) {
            drop(session.commands.send(ControlCommand::Resolution(json)));
        }
    }
    if full {
        if let Some([min, max]) = result.output.workpiece.as_ref().and_then(|piece| piece.visible_bounds_mm) {
            let request = PinRequest { min, max, level: 0 };
            if let Ok(json) =
                serde_json::to_string(&ResolutionCommand::RequestLevel { request, ttl_ms: 10_000 })
            {
                drop(session.commands.send(ControlCommand::Resolution(json)));
            }
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Overrides {
    output: Option<String>,
    size: Option<[u32; 2]>,
    width: Option<u32>,
    height: Option<u32>,
    pose_offset: Option<Transform>,
    noise_seed: Option<u32>,
    effects: Option<Vec<SensorEffect>>,
    lighting: Option<LightingOverride>,
    material_colors: Option<BTreeMap<String, [u8; 3]>>,
    passes: Option<Vec<String>>,
}
