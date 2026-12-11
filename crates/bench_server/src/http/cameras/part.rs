//! Part of `cameras`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) async fn submit(
    state: &Shared,
    session: &SessionHandle,
    input: RenderInput,
) -> Result<RenderResult, ApiError> {
    // Keep the accepted snapshot's mappings alive if stock is replaced while this request is queued.
    let store = if let Some(piece) = input
        .workpiece
        .as_ref()
        .filter(|_| input.outputs.iter().any(|kind| !matches!(kind.as_str(), "info" | "scene.json")))
    {
        let store = session
            .tiles
            .render_descriptors()
            .map_err(|error| render_error(RenderFailure::Workpiece(error.to_string())))?
            .filter(|store| store.epoch == piece.epoch)
            .ok_or_else(|| {
                render_error(RenderFailure::Workpiece(
                    "workpiece tile store has yet to publish the requested epoch".into(),
                ))
            })?;
        Some(store)
    } else {
        None
    };
    enqueue(state, input, store).await
}

/// Queue one render request and wait for the renderer's reply.
pub(in crate::http) async fn enqueue(
    state: &Shared,
    input: RenderInput,
    store: Option<Arc<bench_workpiece::shm::store_reader::StoreDescriptors>>,
) -> Result<RenderResult, ApiError> {
    use std::sync::mpsc::TrySendError;
    let queue = state
        .render_queue
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .ok_or_else(|| render_error(RenderFailure::Unavailable))?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    queue
        .try_send(RenderJob {
            input,
            store,
            reply: sender,
            deadline: Instant::now() + REQUEST_TIMEOUT,
            metric: state.counters.render_queued(),
        })
        .map_err(|error| match error {
            TrySendError::Full(_) => render_error(RenderFailure::QueueFull),
            TrySendError::Disconnected(_) => render_error(RenderFailure::Unavailable),
        })?;
    tokio::time::timeout(REQUEST_TIMEOUT, receiver)
        .await
        .map_err(|_| render_error(RenderFailure::Expired))?
        .map_err(|_| render_error(RenderFailure::Restarting))?
        .map_err(render_error)
}

pub(super) fn content_type(kind: &str) -> Option<&'static str> {
    match kind {
        "render.png" | "depth.png" | "segmentation.png" | "normals.png" => Some("image/png"),
        "render.jpg" => Some("image/jpeg"),
        "depth.pfm" | "segmentation.u32" => Some("application/octet-stream"),
        "info" | "scene.json" => Some("application/json"),
        _ => None,
    }
}

pub(super) fn image_response(
    kind: &str,
    response: (RenderResult, Arc<Snapshot>),
) -> Result<Response, ApiError> {
    let (result, snapshot) = response;
    let mut result_response =
        ([(header::CONTENT_TYPE, content_type(kind).unwrap_or("application/octet-stream"))], result.bytes)
            .into_response();
    add_headers(&mut result_response, &result.output, result.worker_pid, &snapshot)?;
    Ok(result_response)
}

pub(super) fn add_headers(
    response: &mut Response,
    output: &bench_wire::ipc::RenderOutput,
    worker_pid: u32,
    snapshot: &Snapshot,
) -> Result<(), ApiError> {
    let headers = response.headers_mut();
    let mut add = |name, value: String| -> Result<(), ApiError> {
        headers.insert(
            name,
            HeaderValue::from_str(&value).map_err(|error| ApiError::internal(error.to_string()))?,
        );
        Ok(())
    };
    add("x-snapshot-id", snapshot.snapshot_id.to_string())?;
    add("x-sim-time-us", snapshot.sim_time_us.to_string())?;
    add("x-render-backend", output.backend.clone())?;
    add("x-render-ms", output.milliseconds.to_string())?;
    add("x-render-worker-pid", worker_pid.to_string())?;
    if let Some(piece) = &output.workpiece {
        add("x-workpiece-epoch", piece.epoch.to_string())?;
        add("x-workpiece-versions", format!("{}..{}", piece.versions[0], piece.versions[1]))?;
        add("x-workpiece-stable", piece.stable.to_string())?;
        add("x-render-tile-cache-hits", piece.tile_cache_hits.to_string())?;
        add("x-render-tile-bytes-copied", piece.tile_bytes_copied.to_string())?;
        add("x-render-mesh-cache-hit", piece.mesh_cache_hit.to_string())?;
        add("x-level-min", piece.levels[0].to_string())?;
        add("x-level-max", piece.levels[1].to_string())?;
        add("x-resolution-complete", piece.resolution_complete.to_string())?;
    }
    if !output.labels.is_empty() {
        let legend: BTreeMap<_, _> = output.labels.iter().map(|(id, name)| (id.to_string(), name)).collect();
        let data = serde_json::to_vec(&legend).map_err(|error| ApiError::internal(error.to_string()))?;
        if data.len() < 12 * 1024 {
            add("x-segmentation-legend", base64::engine::general_purpose::STANDARD.encode(data))?;
        }
    }
    Ok(())
}

pub(in super::super) async fn image(
    State(state): State<Shared>,
    Path((machine, id, kind)): Path<(String, String, String)>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let camera = find_camera(&state, &machine, &id)?;
    if kind == "stream.mjpg" {
        return stream(state, machine, camera, query).await;
    }
    if content_type(&kind).is_none() || kind == "scene.json" {
        return Err(ApiError::not_found("not_found", "unknown camera output"));
    }
    image_response(&kind, capture(&state, &machine, Some(camera), &[&kind], &query).await?)
}

pub(in super::super) async fn scene(
    State(state): State<Shared>,
    Path(machine): Path<String>,
) -> Result<Response, ApiError> {
    image_response(
        "scene.json",
        capture(&state, &machine, None, &["scene.json"], &ImageQuery::default()).await?,
    )
}

pub(in super::super) async fn preview(
    State(state): State<Shared>,
    Path(machine): Path<String>,
    Query(query): Query<ImageQuery>,
    Json(camera): Json<CameraDefinition>,
) -> Result<Response, ApiError> {
    image_response("render.png", capture(&state, &machine, Some(camera), &["render.png"], &query).await?)
}

pub(in super::super) async fn render_post(
    State(state): State<Shared>,
    Path((machine, id, action)): Path<(String, String, String)>,
    Query(mut query): Query<ImageQuery>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let options: Overrides = if body.is_empty() {
        Overrides::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|error| ApiError::new(StatusCode::BAD_REQUEST, "invalid_query", error.to_string()))?
    };
    let mut camera = find_camera(&state, &machine, &id)?;
    if options.size.is_some() && (options.width.is_some() || options.height.is_some()) {
        return Err(invalid_query("size cannot be combined with width or height"));
    }
    let [width, height] = options.size.unwrap_or([
        options.width.unwrap_or(camera.image.width),
        options.height.unwrap_or(camera.image.height),
    ]);
    if [width, height] != [camera.image.width, camera.image.height] {
        check_image_size(width, height)?;
        resize(&mut camera, width, height);
    }
    query.pose_offset = options.pose_offset;
    if let Some(effects) = options.effects {
        camera.effects = effects;
    }
    if let Some(noise_seed) = options.noise_seed {
        for effect in &mut camera.effects {
            if let SensorEffect::Noise { seed, .. } = effect {
                *seed = noise_seed;
            }
        }
    }
    if let Some(lighting) = options.lighting {
        camera.lighting = lighting;
    }
    if let Some(colors) = options.material_colors.filter(|colors| !colors.is_empty()) {
        let table = MaterialTable::with_user(&state.config.data_dir)
            .map_err(|error| ApiError::internal(error.to_string()))?;
        for (name, rgb) in colors {
            let material =
                table.by_name(&name).ok_or_else(|| invalid_query(&format!("unknown material {name:?}")))?;
            query.material_colors.insert(material.id.0, rgb);
        }
    }
    match action.as_str() {
        "batch" => {
            if options.output.is_some() {
                return Err(invalid_query("use passes to select batch outputs"));
            }
            let kinds = batch_kinds(options.passes.as_deref())?;
            batch(&state, &machine, camera, &kinds, &query).await
        }
        "render" => {
            if options.passes.is_some() {
                return Err(invalid_query("use output to select a single image"));
            }
            let kind = options.output.as_deref().unwrap_or("render.png");
            if content_type(kind).is_none() || matches!(kind, "info" | "scene.json") {
                return Err(invalid_query("unknown image output"));
            }
            image_response(kind, capture(&state, &machine, Some(camera), &[kind], &query).await?)
        }
        _ => Err(ApiError::not_found("not_found", "unknown camera action")),
    }
}

pub(super) fn batch_kinds(passes: Option<&[String]>) -> Result<Vec<&'static str>, ApiError> {
    let Some(passes) = passes else {
        return Ok(vec!["render.png", "depth.pfm", "segmentation.u32"]);
    };
    let mut kinds = Vec::new();
    for pass in passes {
        let kind = match pass.as_str() {
            "color" => "render.png",
            "depth" => "depth.pfm",
            "segmentation" => "segmentation.u32",
            "normals" => "normals.png",
            _ => return Err(invalid_query("passes must contain color, depth, segmentation or normals")),
        };
        if kinds.contains(&kind) {
            return Err(invalid_query("passes must not repeat"));
        }
        kinds.push(kind);
    }
    if kinds.is_empty() {
        return Err(invalid_query("passes must contain at least one output"));
    }
    Ok(kinds)
}

pub(super) async fn batch(
    state: &Shared,
    machine: &str,
    camera: CameraDefinition,
    kinds: &[&str],
    query: &ImageQuery,
) -> Result<Response, ApiError> {
    let (result, snapshot) = capture(state, machine, Some(camera), kinds, query).await?;
    let mut parts = Vec::with_capacity(kinds.len() * 3 + 1);
    let mut start = 0;
    for (&kind, &end) in kinds.iter().zip(&result.output.ends) {
        let bytes = result.bytes.slice(start..end as usize);
        parts.push(Bytes::from(format!(
            "--{PART_BOUNDARY}\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-ID: {kind}\r\n\r\n",
            content_type(kind).expect("fixed output"),
            bytes.len()
        )));
        parts.push(bytes);
        parts.push(Bytes::from_static(b"\r\n"));
        start = end as usize;
    }
    parts.push(Bytes::from(format!("--{PART_BOUNDARY}--\r\n")));
    let len = parts.iter().map(Bytes::len).sum::<usize>();
    let body = Body::from_stream(futures_util::stream::iter(parts.into_iter().map(Ok::<_, std::io::Error>)));
    let mut response = ([(header::CONTENT_TYPE, format!("multipart/mixed; boundary={PART_BOUNDARY}"))], body)
        .into_response();
    response.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    add_headers(&mut response, &result.output, result.worker_pid, &snapshot)?;
    Ok(response)
}

pub(super) async fn stream(
    state: Shared,
    machine: String,
    camera: CameraDefinition,
    query: ImageQuery,
) -> Result<Response, ApiError> {
    let frame = capture(&state, &machine, Some(camera.clone()), &["render.jpg"], &query).await?;
    let camera_id = camera.id.0;
    let mut interval =
        tokio::time::interval(Duration::from_secs_f64(1.0 / f64::from(query.fps.unwrap_or(10))));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;
    let closing = state.closing.subscribe();
    let frames = futures_util::stream::unfold(
        (
            state,
            machine,
            camera_id,
            query,
            interval,
            closing,
            DefinitionReadCache::default(),
            Some((frame.0.bytes, frame.1.snapshot_id, frame.1.sim_time_us, frame.0.worker_pid)),
        ),
        |(state, machine, camera_id, query, mut interval, mut closing, mut definition_cache, first)| async move {
            let (bytes, snapshot_id, sim_time_us, worker_pid) = if let Some(first) = first {
                first
            } else {
                loop {
                    tokio::select! {
                        biased;
                        _ = closing.wait_for(|closed| *closed) => return None,
                        _ = interval.tick() => {}
                    }
                    let definition = state.library.read_cached(&machine, &mut definition_cache).ok()?;
                    let camera = camera_from_definition(&state, &machine, &camera_id, definition).ok()?;
                    match capture(&state, &machine, Some(camera), &["render.jpg"], &query).await {
                        Ok((result, snapshot)) => {
                            break (
                                result.bytes,
                                snapshot.snapshot_id,
                                snapshot.sim_time_us,
                                result.worker_pid,
                            );
                        }
                        Err(error)
                            if matches!(
                                error.code,
                                "too_many_requests"
                                    | "render_restarting"
                                    | "device_lost"
                                    | "workpiece_unavailable"
                            ) => {}
                        Err(_) => return None,
                    }
                }
            };
            let mut part = format!("--{PART_BOUNDARY}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nX-Snapshot-Id: {snapshot_id}\r\nX-Sim-Time-Us: {sim_time_us}\r\nX-Render-Worker-Pid: {worker_pid}\r\n\r\n", bytes.len()).into_bytes();
            part.extend_from_slice(&bytes);
            part.extend_from_slice(b"\r\n");
            Some((
                Ok::<_, std::io::Error>(Bytes::from(part)),
                (state, machine, camera_id, query, interval, closing, definition_cache, None),
            ))
        },
    );
    let mut response = (
        [(header::CONTENT_TYPE, format!("multipart/x-mixed-replace; boundary={PART_BOUNDARY}"))],
        Body::from_stream(frames),
    )
        .into_response();
    add_headers(&mut response, &frame.0.output, frame.0.worker_pid, &frame.1)?;
    Ok(response)
}
