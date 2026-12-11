//! The supervised headless camera renderer process.
use bench_config::definition::{CameraScene, Transform};
use bench_config::ToolLibrary;
use bench_render::{
    gpu::{RenderPasses, Renderer, WorkpieceDraw},
    scene, tiles,
};
use bench_types::resolution::{ViewCamera, ViewportPx};
use bench_wire::channel::{ControlChannel, OwnedReceived};
use bench_wire::ipc::{
    build_id, MainToRenderer, RenderInput, RenderOutput, RenderTimings, RenderView, RenderWorkpiece,
    RendererHello, RendererToMain, TileStoreAnnounce,
};
use bench_wire::memfd;
use bench_workpiece::{
    materials::MaterialTable, resolution::view::ViewState, shm::store_reader::StoreReader,
};
use glam::{DAffine3, DVec3};
use std::os::fd::{AsRawFd, OwnedFd};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

fn control_fd() -> Option<i32> {
    std::env::args().find_map(|arg| arg.strip_prefix("--control-fd=").and_then(|value| value.parse().ok()))
}

fn main() {
    if let Some(fd) = control_fd() {
        std::process::exit(serve(&ControlChannel::from_raw(fd)));
    }
    println!("smoothie-bench-render {}", env!("CARGO_PKG_VERSION"));
}

fn serve(channel: &ControlChannel) -> i32 {
    let OwnedReceived::Message { message: MainToRenderer::Configure { settings_json: backend }, .. } =
        channel.recv_owned::<MainToRenderer>(5_000)
    else {
        return 2;
    };
    if backend == "software" {
        let Some(path) = bench_render::gpu::software_icd() else {
            return exiting(channel, "the lavapipe Vulkan manifest is missing (package mesa-vulkan-drivers)");
        };
        // The renderer has not started the Vulkan device or any worker threads.
        std::env::set_var("VK_DRIVER_FILES", &path);
        std::env::set_var("VK_ICD_FILENAMES", &path);
    }
    let mut renderer = match Renderer::new(&backend) {
        Ok(renderer) => renderer,
        Err(reason) => return exiting(channel, reason),
    };
    let software = renderer.is_software();
    let backend = if software { "software" } else { "gpu" };
    let hello = RendererHello {
        pid: std::process::id(),
        build_id: std::env::var("BENCH_TEST_BUILD_ID").unwrap_or_else(|_| build_id()),
        backend: backend.into(),
        adapter: renderer.adapter.name.clone(),
        software,
    };
    if channel.send(0, &RendererToMain::Hello(hello), &[]).is_err() {
        return 2;
    }
    let mut store = None;
    let mut tile_cache = tiles::TileCache::default();
    let mut mesh_cache = tiles::MeshCache::default();
    let mut store_error = None;
    let mut recovered_device = false;
    loop {
        match channel.recv_owned::<MainToRenderer>(-1) {
            OwnedReceived::Message { message: MainToRenderer::Shutdown { .. }, .. } => {
                let _ = channel.send(0, &RendererToMain::Exiting { reason: "shutdown".into() }, &[]);
                return 0;
            }
            OwnedReceived::Message { message: MainToRenderer::TileStore(announcement), fds, .. } => {
                if announcement.directory {
                    store_error = None;
                }
                if let Err(reason) = add_store(&mut store, &announcement, &fds) {
                    store = None;
                    store_error.get_or_insert(reason);
                }
            }
            OwnedReceived::Message { header, message: MainToRenderer::Render, fds } => {
                if renderer.device_lost() {
                    if recovered_device {
                        return exiting(channel, "camera device lost after recreation");
                    }
                    renderer = match Renderer::new(backend) {
                        Ok(renderer) => renderer,
                        Err(reason) => {
                            return exiting(channel, format!("camera device recreation failed: {reason}"))
                        }
                    };
                    recovered_device = true;
                }
                let mut result = match store_error.take() {
                    Some(reason) => Err(format!("workpiece unavailable: {reason}")),
                    None => catch_unwind(AssertUnwindSafe(|| {
                        render(&renderer, backend, store.as_ref(), fds, (&mut tile_cache, &mut mesh_cache))
                    }))
                    .unwrap_or_else(|_| {
                        renderer.discard_job_caches();
                        tile_cache = tiles::TileCache::default();
                        mesh_cache = tiles::MeshCache::default();
                        Err("camera renderer panicked during capture".into())
                    }),
                };
                if renderer.device_lost() {
                    result = Err("camera device lost".into());
                }
                let sent = match result {
                    Ok((meta, fd)) => channel.send(
                        header.request_id,
                        &RendererToMain::RenderReply(Ok(Box::new(meta))),
                        &[fd.as_raw_fd()],
                    ),
                    Err(reason) => {
                        channel.send(header.request_id, &RendererToMain::RenderReply(Err(reason)), &[])
                    }
                };
                if sent.is_err() {
                    return 2;
                }
            }
            OwnedReceived::Message { .. } | OwnedReceived::Timeout => {}
            OwnedReceived::Closed => return 0,
            OwnedReceived::Invalid(error) => {
                eprintln!("renderer: protocol error: {error}");
                return 3;
            }
        }
    }
}

fn exiting(channel: &ControlChannel, reason: impl Into<String>) -> i32 {
    let _ = channel.send(0, &RendererToMain::Exiting { reason: reason.into() }, &[]);
    1
}

fn add_store(
    store: &mut Option<StoreReader>,
    update: &TileStoreAnnounce,
    fds: &[OwnedFd],
) -> Result<(), String> {
    let mut segments = fds;
    if update.directory && update.slots {
        let [directory, readers, rest @ ..] = fds else {
            return Err("missing tile store descriptors".into());
        };
        if let Some(reader) = store.as_mut().filter(|reader| reader.store_id() == update.store_id) {
            if reader.superseded() {
                reader.replace_directory(directory.as_raw_fd()).map_err(|error| error.to_string())?;
            }
        } else {
            *store = None;
            *store = Some(
                StoreReader::open(directory.as_raw_fd(), readers.as_raw_fd())
                    .map_err(|error| error.to_string())?,
            );
        }
        segments = rest;
    }
    let reader = store
        .as_mut()
        .filter(|reader| reader.store_id() == update.store_id)
        .ok_or("tile store identity mismatch")?;
    if segments.len() != update.segments.len() {
        return Err("tile segment descriptor count mismatch".into());
    }
    for (index, fd) in update.segments.iter().zip(segments) {
        if !reader.has_segment(*index) {
            reader.add_segment(*index, fd.as_raw_fd()).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn render(
    renderer: &Renderer,
    backend: &str,
    store: Option<&StoreReader>,
    files: Vec<OwnedFd>,
    caches: (&mut tiles::TileCache, &mut tiles::MeshCache),
) -> Result<(RenderOutput, OwnedFd), String> {
    let started = Instant::now();
    let [file] =
        <[OwnedFd; 1]>::try_from(files).map_err(|_| "render request requires one payload descriptor")?;
    let bytes = memfd::read(file, 8 * 1024 * 1024).map_err(|error| error.to_string())?;
    let request: RenderInput = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    let definition = serde_json::from_str(&request.definition).map_err(|error| error.to_string())?;
    let camera =
        request.camera.as_deref().map(serde_json::from_str).transpose().map_err(|error| error.to_string())?;
    let tool_library =
        request.tool.as_ref().map(|_| ToolLibrary::with_user(&request.data_dir)).transpose()?;
    let tool = request.tool.as_ref().zip(tool_library.as_ref());
    let camera_offset = request
        .camera_offset
        .map(|[translation, rotation_euler_deg]| Transform { translation, rotation_euler_deg });
    let (mut scene, camera) =
        scene::resolve(&definition, &request.joint_values, camera.as_ref(), camera_offset, tool)?;
    let needs_pixels = request.outputs.iter().any(|output| !matches!(output.as_str(), "info" | "scene.json"));
    let machine_from_part = DAffine3::from_cols_array(&scene.part_transform);
    let stock_origin =
        request.workpiece.as_ref().map_or(DVec3::ZERO, |piece| DVec3::from_array(piece.origin_in_machine_mm));
    let machine_from_stock = machine_from_part * DAffine3::from_translation(stock_origin);
    let view = camera.as_ref().map(|camera| camera.view_in_part(machine_from_stock));
    let render_view = view.as_ref().zip(camera.as_ref()).map(|(view, camera)| {
        let (position, target, up, fov_deg, height_mm) = match *view {
            ViewCamera::Perspective { position, target, up, fov_y_deg } => {
                (position, target, up, Some(fov_y_deg), None)
            }
            ViewCamera::Orthographic { position, target, up, height_mm } => {
                (position, target, up, None, Some(height_mm))
            }
        };
        RenderView { position, target, up, fov_deg, height_mm, size: camera.size }
    });
    let prepared = Instant::now();
    let workpiece = if let Some(summary) = request.workpiece.as_ref().filter(|_| needs_pixels) {
        let store = store.ok_or("workpiece tile store unavailable")?;
        let camera = camera.as_ref().ok_or("camera is required")?;
        let [width, height] = camera.size;
        let view = view
            .as_ref()
            .and_then(|view| ViewState::new(view, ViewportPx { width, height }))
            .ok_or("invalid camera frustum")?;
        Some(
            tiles::copy_mesh(caches, store, summary, &view, request.full_resolution, request.target_pixels)
                .map_err(|error| format!("workpiece unavailable: {error}"))?,
        )
    } else {
        None
    };
    let tiles_ready = Instant::now();
    let pixels = if needs_pixels {
        let camera = camera.as_ref().ok_or("the render requires a camera")?;
        scene.load_meshes(&request.data_dir)?;
        let materials = workpiece
            .as_ref()
            .map(|_| MaterialTable::with_user(&request.data_dir))
            .transpose()
            .map_err(|error| error.to_string())?;
        let mesh = workpiece.as_ref().zip(materials.as_ref()).map(|(piece, materials)| WorkpieceDraw {
            meshes: &piece.meshes,
            materials,
            material_colors: &request.material_colors,
            machine_from_stock,
        });
        let mut passes = RenderPasses::default();
        for output in &request.outputs {
            match output.as_str() {
                "render.png" | "render.jpg" => passes.color = true,
                "depth.pfm" | "depth.png" => passes.depth = true,
                "segmentation.u32" | "segmentation.png" => passes.segmentation = true,
                "normals.png" => passes.normals = true,
                _ => {}
            }
        }
        Some(renderer.render(&scene, camera, mesh, request.sim_time_us, passes)?)
    } else {
        None
    };
    let pixels_ready = Instant::now();
    let mut attachments = Vec::with_capacity(request.outputs.len());
    let mut ends = Vec::with_capacity(request.outputs.len());
    let mut offset = 0u64;
    for kind in &request.outputs {
        let encoded = match kind.as_str() {
            "info" => serde_json::to_vec(&camera.as_ref().ok_or("camera is required")?.info())
                .map_err(|error| error.to_string())?,
            "scene.json" => serde_json::to_vec(&CameraScene {
                nodes: scene.nodes.clone(),
                light_direction: scene.light_direction,
                part_transform: scene.part_transform,
                workpiece: request.workpiece.clone(),
            })
            .map_err(|error| error.to_string())?,
            kind => pixels.as_ref().ok_or("image data missing")?.encode(
                kind,
                request.quality,
                request.depth_range_mm.unwrap_or([1.0, 5000.0]),
            )?,
        };
        offset += encoded.len() as u64;
        ends.push(offset);
        attachments.push(encoded);
    }
    let labels = if request.outputs.iter().any(|kind| kind.starts_with("segmentation.")) {
        let mut labels: Vec<_> = scene.nodes.iter().map(|node| (node.label, node.id.clone())).collect();
        if let Some(piece) = request.workpiece.as_ref() {
            labels.push((3 << 16 | 1, format!("workpiece/{}", piece.id)));
        }
        labels
    } else {
        Vec::new()
    };
    let workpiece = workpiece.map(|piece| RenderWorkpiece {
        epoch: piece.epoch,
        versions: piece.versions,
        stable: piece.stable,
        levels: piece.levels,
        mesh_level: piece.mesh_level,
        resolution_complete: piece.resolution_complete,
        tile_cache_hits: piece.tile_cache_hits,
        tile_bytes_copied: piece.tile_bytes_copied as u64,
        mesh_cache_hit: piece.mesh_cache_hit,
        visible_bounds_mm: piece.visible_bounds.map(|bounds| [bounds.min.to_array(), bounds.max.to_array()]),
    });
    let encoded = Instant::now();
    let descriptor = memfd::seal_parts(c"sb-camera-output", attachments.iter().map(Vec::as_slice))
        .map_err(|error| error.to_string())?;
    let sealed = Instant::now();
    let timing = |later: Instant, earlier: Instant| later.duration_since(earlier).as_micros() as u64;
    Ok((
        RenderOutput {
            ends,
            backend: backend.into(),
            milliseconds: sealed.duration_since(started).as_millis() as u64,
            timings: RenderTimings {
                prepare_us: timing(prepared, started),
                tiles_us: timing(tiles_ready, prepared),
                raster_and_readback_us: timing(pixels_ready, tiles_ready),
                encode_us: timing(encoded, pixels_ready),
                seal_us: timing(sealed, encoded),
            },
            labels,
            view: render_view,
            workpiece,
        },
        descriptor,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_workpiece::shm::{layout::slots, store_writer::StoreWriter};

    #[test]
    fn camera_reader_recovers_after_all_shared_store_slots_are_occupied() {
        let writer = StoreWriter::create(0xface, 1, 64 * 1024).unwrap();
        let store = writer.full_announcement();
        let directory = store.directory.unwrap();
        let readers = store.slots.unwrap();
        let mut occupied: Vec<_> =
            (0..slots::COUNT).map(|_| StoreReader::open(directory, readers).unwrap()).collect();
        let duplicate = occupied[0].descriptors().unwrap();
        let announce = TileStoreAnnounce {
            store_id: store.store_id,
            workpiece_epoch: 1,
            directory: true,
            slots: true,
            segments: vec![],
        };
        let descriptors = [duplicate.directory, duplicate.slots];
        let mut active = None;
        assert!(add_store(&mut active, &announce, &descriptors).unwrap_err().contains("no free reader slot"));
        drop(occupied.pop());
        add_store(&mut active, &announce, &descriptors).unwrap();
        assert_eq!(active.unwrap().store_id(), store.store_id);
    }
}
