//! Benchmark the production renderer child and the same descriptor protocol used by the server.
use bench_config::machine_template;
use bench_types::workpiece::WorkpieceSummary;
use bench_wire::channel::{ControlChannel, OwnedReceived, MAX_DESCRIPTORS};
use bench_wire::ipc::{
    build_id, MainToRenderer, RenderInput, RenderTimings, RendererToMain, TileStoreAnnounce,
};
use bench_wire::memfd;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::shm::record::{encode_record, RecordGeometry};
use bench_workpiece::shm::store_writer::{StoreWriter, TileUpdate};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use serde_json::json;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Child, Command};
use std::time::Instant;

/// Timing data for one resolution and attachment combination.
#[derive(Debug)]
pub struct Measurement {
    /// Median elapsed milliseconds, including transport and encoding.
    pub p50_ms: f64,
    /// 95th percentile elapsed milliseconds, including transport and encoding.
    pub p95_ms: f64,
}

/// Untimed captures before each size is measured: the software rasterizer compiles and caches its shaders on first use.
const WARMUP_CAPTURES: usize = 8;

/// Measure the default mill and 100×100 mm aluminum workpiece through a fresh renderer child.
pub fn run(binary: &Path, backend: &str, samples: usize) -> Result<Vec<Measurement>, String> {
    if !(1..=10_000).contains(&samples) {
        return Err("bench-render samples must be 1..=10000".into());
    }
    let (writer, workpiece) = stock()?;
    let definition = machine_template("mill_3axis_300")
        .ok_or("default mill template missing")?
        .definition()
        .map_err(|error| error.to_string())?;
    let mut camera = definition.cameras.first().ok_or("default mill overview camera missing")?.clone();
    let (renderer, render_backend) = start(binary, backend)?;
    let template = serde_json::to_string(&definition).map_err(|error| error.to_string())?;
    let mut results = Vec::new();
    let mut id = 0;
    // The fixture uses one unchanged store. The production dispatcher sends its mappings once.
    renderer.announce(id, &writer)?;
    for (width, height) in [(640, 480), (1280, 720), (1920, 1080)] {
        camera.image.width = width;
        camera.image.height = height;
        let outputs = if width == 1920 {
            &["render.png", "depth.pfm", "segmentation.u32"][..]
        } else {
            &["render.png"][..]
        };
        let data = RenderInput {
            data_dir: ".".into(),
            tool: None,
            definition: template.clone(),
            camera: Some(serde_json::to_string(&camera).map_err(|error| error.to_string())?),
            camera_offset: None,
            material_colors: std::collections::BTreeMap::default(),
            sim_time_us: 0,
            // The template's power-on position in tree order (Y, X, Z).
            joint_values: vec![150.0, 150.0, -50.0],
            workpiece: Some(workpiece.clone()),
            outputs: outputs.iter().map(|output| (*output).to_owned()).collect(),
            quality: 90,
            depth_range_mm: None,
            full_resolution: true,
            target_pixels: 1.25,
        };
        let bytes = serde_json::to_vec(&data).map_err(|error| error.to_string())?;
        let mut elapsed = Vec::with_capacity(samples);
        let mut worker_ms = Vec::with_capacity(samples);
        let mut stage_samples = ["prepare_us", "tiles_us", "raster_and_readback_us", "encode_us", "seal_us"]
            .map(|name| (name, Vec::with_capacity(samples)));

        for capture in 0..samples + WARMUP_CAPTURES {
            id += 1;
            let start = Instant::now();
            let payload =
                memfd::seal(c"sb-camera-bench-request", &bytes).map_err(|error| error.to_string())?;
            let (worker, stage) = renderer.render(id, payload.as_raw_fd(), outputs.len(), capture == 0)?;
            let capture = capture.saturating_sub(WARMUP_CAPTURES - 1);
            if capture > 0 {
                elapsed.push(start.elapsed().as_secs_f64() * 1000.0);
                worker_ms.push(worker);
                for ((_, samples), duration) in stage_samples.iter_mut().zip([
                    stage.prepare_us,
                    stage.tiles_us,
                    stage.raster_and_readback_us,
                    stage.encode_us,
                    stage.seal_us,
                ]) {
                    samples.push(duration);
                }
            }
        }
        elapsed.sort_by(f64::total_cmp);
        worker_ms.sort_unstable();
        let p50 = (samples - 1) / 2;
        let p95 = (samples * 95).div_ceil(100) - 1;
        let stages: serde_json::Map<_, _> = stage_samples
            .into_iter()
            .map(|(name, mut samples)| {
                samples.sort_unstable();
                (name.to_owned(), json!({"p50": samples[p50], "p95": samples[p95]}))
            })
            .collect();
        let measure = Measurement { p50_ms: elapsed[p50], p95_ms: elapsed[p95] };
        println!(
            "{}",
            json!({"type":"result", "backend":render_backend, "width":width,
            "height":height, "passes":outputs, "samples":samples, "p50_ms":measure.p50_ms,
            "p95_ms":measure.p95_ms, "worker_p50_ms":worker_ms[p50], "worker_p95_ms":worker_ms[p95],
            "worker_stages": stages})
        );
        results.push(measure);
    }
    Ok(results)
}

fn stock() -> Result<(StoreWriter, WorkpieceSummary), String> {
    let max = DVec3::new(100.0, 100.0, 25.0);
    let aluminum = MaterialTable::builtin().by_name("aluminum_6061").ok_or("missing built-in aluminum")?.id;
    let config =
        WorkpieceConfig::new("stock", DVec3::ZERO, max, 1.0, InitialShape::Block { material: aluminum });
    let stock = TriDexelWorkpiece::create(config, 1).map_err(|error| error.to_string())?;
    let updates = stock
        .tiles()
        .map(|(id, tile)| {
            let mut bytes = vec![];
            encode_record(tile.as_ref(), &RecordGeometry::of(stock.dims(), *id), 1, &mut bytes);
            TileUpdate { id: *id, version: tile.version, record: Some(bytes) }
        })
        .collect::<Vec<_>>();
    let mut writer = StoreWriter::create(1, 1, 1 << 20).map_err(|error| error.to_string())?;
    writer.publish(&updates, stock.version()).map_err(|error| error.to_string())?;
    let stats = stock.stats();
    let summary = WorkpieceSummary {
        id: "stock".into(),
        name: "Stock".into(),
        full_pitch_mm: 1.0,
        mode: "full".into(),
        bounds_min_mm: [0.0; 3],
        bounds_max_mm: max.to_array(),
        origin_in_machine_mm: [90.0, -60.0, 18.0],
        cell_edge_mm: stock.dims().cell_side(),
        tile_edge_nominal: 32,
        tile_count_allocated: stats.tiles,
        memory_bytes: stats.memory_bytes,
        materials_present: vec!["aluminum_6061".into()],
        epoch: stats.epoch,
        version: stats.version,
        volume_mm3: max.x * max.y * max.z,
        removed_mm3: 0.0,
        added_mm3: None,
        milling_removed_mm3: None,
        milling_tip_part_mm: None,
        checksum: format!("{:016x}", stock.checksum()),
        frame: "part".into(),
        notes: vec![],
    };
    Ok((writer, summary))
}

struct RendererChild {
    child: Child,
    control: ControlChannel,
}

fn start(binary: &Path, backend: &str) -> Result<(RendererChild, String), String> {
    let (control, other) = ControlChannel::pair().map_err(|error| error.to_string())?;
    let child = {
        let _spawn = bench_boards::child::spawn_guard();
        let fd = other.make_inheritable();
        let child = Command::new(binary).arg(format!("--control-fd={fd}")).env("LP_NUM_THREADS", "8").spawn();
        drop(other);
        child.map_err(|error| format!("{}: {error}", binary.display()))?
    };
    let renderer = RendererChild { child, control };
    renderer
        .control
        .send(0, &MainToRenderer::Configure { settings_json: backend.into() }, &[])
        .map_err(|error| error.to_string())?;
    match renderer.control.recv_owned(20_000) {
        OwnedReceived::Message { message: RendererToMain::Hello(hello), .. }
            if hello.build_id == build_id() =>
        {
            Ok((renderer, hello.backend))
        }
        OwnedReceived::Message { message: RendererToMain::Exiting { reason }, .. } => Err(reason),
        OwnedReceived::Invalid(error) => Err(format!("invalid renderer handshake: {error}")),
        _ => Err("renderer did not complete its handshake or a different binary was used".into()),
    }
}

impl RendererChild {
    fn announce(&self, id: u64, writer: &StoreWriter) -> Result<(), String> {
        let store = writer.full_announcement();
        let send = |initial, segments: &[(u16, std::os::fd::RawFd)]| {
            let mut fds = Vec::new();
            if initial {
                fds.extend([
                    store.directory.ok_or("unannounced tile directory")?,
                    store.slots.ok_or("unannounced reader slots")?,
                ]);
            }
            fds.extend(segments.iter().map(|(_, fd)| fd));
            let message = MainToRenderer::TileStore(TileStoreAnnounce {
                store_id: store.store_id,
                workpiece_epoch: 1,
                directory: initial,
                slots: initial,
                segments: segments.iter().map(|(index, _)| *index).collect(),
            });
            self.control.send(id, &message, &fds).map_err(|error| error.to_string())
        };
        let (first, rest) = store.segments.split_at(store.segments.len().min(MAX_DESCRIPTORS - 2));
        send(true, first)?;
        for segments in rest.chunks(MAX_DESCRIPTORS) {
            send(false, segments)?;
        }
        Ok(())
    }

    fn render(
        &self,
        id: u64,
        fd: std::os::fd::RawFd,
        attachments: usize,
        warmup: bool,
    ) -> Result<(u64, RenderTimings), String> {
        self.control.send(id, &MainToRenderer::Render, &[fd]).map_err(|error| error.to_string())?;
        match self.control.recv_owned::<RendererToMain>(30_000) {
            OwnedReceived::Message { header, message: RendererToMain::RenderReply(result), fds }
                if header.request_id == id =>
            {
                let output = result?;
                let [fd] =
                    <[_; 1]>::try_from(fds).map_err(|_| "invalid renderer benchmark descriptor count")?;
                let mapped = memfd::map(fd, 256 * 1024 * 1024).map_err(|error| error.to_string())?;
                let pixels = mapped.as_ref();
                if output.ends.len() != attachments
                    || output.ends.last() != Some(&(pixels.len() as u64))
                    || !pixels.starts_with(b"\x89PNG\r\n\x1a\n")
                    || output.workpiece.is_none()
                {
                    return Err(
                        "renderer benchmark reply did not contain the requested images and stock".into()
                    );
                }
                if warmup && attachments == 3 {
                    let from = usize::try_from(output.ends[1]).map_err(|error| error.to_string())?;
                    let labels = pixels.get(from + 8..).ok_or("missing benchmark segmentation attachment")?;
                    if !labels.chunks_exact(4).any(|label| label[2] == 3) {
                        return Err("the benchmark camera cannot see the aluminum workpiece".into());
                    }
                }
                Ok((output.milliseconds, output.timings))
            }
            OwnedReceived::Invalid(error) => Err(format!("invalid renderer benchmark reply: {error}")),
            _ => Err("renderer did not reply to the benchmark capture".into()),
        }
    }
}

impl Drop for RendererChild {
    fn drop(&mut self) {
        if self.control.send(0, &MainToRenderer::Shutdown { deadline_ms: 2_000 }, &[]).is_ok() {
            let _ = self.control.recv_owned::<RendererToMain>(2_000);
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
