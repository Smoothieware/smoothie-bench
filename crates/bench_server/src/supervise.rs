//! Supervision of a control-socket child (renderer; simulators use the same link): spawn with a control
//! descriptor, handshake (`Hello` with build id), orderly shutdown, and the crash policy (spec 01 sections 1.6.2, 1.12).
use bench_types::processes::{ProcessStatus, SupervisedProcessKind, SupervisedProcessState};
use bench_types::system::GpuInfo;
use bench_types::warning::{RENDER_DEVICE_LOST, SERVER_RENDER_UNAVAILABLE};
use bench_types::{BenchLogger, LogEvent};
use bench_wire::channel::{ControlChannel, Received};
use bench_wire::ipc::{build_id, MainToRenderer, RendererToMain};
use bench_workpiece::shm::store_reader::StoreDescriptors;
use std::collections::BTreeMap;
use std::process::{Child, Command};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};
mod part;
pub(crate) use part::shutdown_child;

/// Last published renderer status. The worker owns the child and does not hold this lock during I/O.
pub type RendererStatus = Arc<Mutex<BTreeMap<String, ProcessStatus>>>;

/// Adapter capabilities from the active child handshake.
pub type RendererGpu = Arc<Mutex<BTreeMap<String, GpuInfo>>>;

/// A separate coalescing restart channel for each renderer process.
pub type RendererRestarts = BTreeMap<String, mpsc::SyncSender<()>>;

/// The bounded queue for camera work sent to the renderer supervisor.
pub type RenderQueue = mpsc::SyncSender<RenderJob>;

/// One request owned by the renderer supervisor until completion.
pub struct RenderJob {
    pub(crate) input: bench_wire::ipc::RenderInput,
    pub(crate) store: Option<Arc<StoreDescriptors>>,
    pub(crate) reply: tokio::sync::oneshot::Sender<Result<RenderResult, RenderFailure>>,
    pub(crate) deadline: Instant,
    pub(crate) metric: crate::metrics::QueuedRender,
}

/// Completed bytes and consistency metadata.
pub struct RenderResult {
    pub(crate) output: bench_wire::ipc::RenderOutput,
    pub(crate) bytes: axum::body::Bytes,
    pub(crate) worker_pid: u32,
}

/// A failure between the HTTP handler and its supervised renderer.
pub enum RenderFailure {
    /// Renderer exited or is starting.
    Restarting,
    /// Renderer could not be initialized or its crash budget was exhausted.
    Unavailable,
    /// The Vulkan device failed while serving this request.
    DeviceLost,
    /// No more camera requests can be submitted to the child control socket.
    QueueFull,
    /// The request exceeded its end-to-end deadline.
    Expired,
    /// The renderer cannot access the requested workpiece publication.
    Workpiece(String),
    /// A response or render error.
    Failed(String),
}

/// Starts the renderer lifecycle worker. Send a value to restart, or drop the sender to shut down.
#[allow(clippy::needless_pass_by_value)] // the service owns its inputs for its lifetime
pub fn start_service(
    binary: std::path::PathBuf,
    backend: String,
    workers: u8,
    status: RendererStatus,
    gpu: RendererGpu,
    logger: Arc<dyn BenchLogger>,
) -> (RendererRestarts, RenderQueue, Vec<tokio::task::JoinHandle<()>>) {
    let workers = workers.clamp(1, 8);
    let (render, jobs) = mpsc::sync_channel::<RenderJob>(usize::from(workers) * 4);
    let jobs = Arc::new(Mutex::new(jobs));
    let cpu_count = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    // Keep software rasterization from consuming the simulator's CPU budget on large hosts.
    let software_threads = (cpu_count / (2 * usize::from(workers))).clamp(1, 4);
    let mut restarts = BTreeMap::new();
    let mut tasks = Vec::new();
    for index in 0..workers {
        let process_id = if index == 0 { "renderer".into() } else { format!("renderer_{index}") };
        let (restart, commands) = mpsc::sync_channel(1);
        restarts.insert(process_id.clone(), restart);
        let worker = Worker {
            binary: binary.clone(),
            backend: backend.clone(),
            process_id,
            status: Arc::clone(&status),
            gpu: Arc::clone(&gpu),
            logger: Arc::clone(&logger),
            commands,
            jobs: Arc::clone(&jobs),
            software_threads,
        };
        tasks.push(tokio::task::spawn_blocking(move || worker.run()));
    }
    (restarts, render, tasks)
}

struct Worker {
    binary: std::path::PathBuf,
    backend: String,
    process_id: String,
    status: RendererStatus,
    gpu: RendererGpu,
    logger: Arc<dyn BenchLogger>,
    commands: mpsc::Receiver<()>,
    jobs: Arc<Mutex<mpsc::Receiver<RenderJob>>>,
    software_threads: usize,
}

impl Worker {
    fn run(self) {
        let Self { binary, backend, process_id, status, gpu, logger, commands, jobs, software_threads } =
            self;
        let mut process = ProcessStatus {
            process_id: process_id.clone(),
            kind: SupervisedProcessKind::Renderer,
            subject: None,
            state: SupervisedProcessState::Starting,
            pid: None,
            started_at: None,
            restarts: 0,
            last_exit: None,
            rss_bytes: 0,
            cpu_percent: 0.0,
        };
        let publish = |process: &ProcessStatus| {
            status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(process_id.clone(), process.clone());
        };
        publish(&process);
        let mut supervisor =
            RendererSupervisor::new(&binary.to_string_lossy(), &[], 5, Duration::from_mins(10));
        supervisor.backend = backend;
        if std::env::var_os("LP_NUM_THREADS").is_none() {
            supervisor.envs.push(("LP_NUM_THREADS".into(), software_threads.to_string()));
        }
        supervisor.try_start(5_000);
        let mut next_id = 1u64;
        loop {
            let prior_restart = supervisor.restart_at;
            supervisor.check(5_000);
            if let Some(restart) = supervisor.restart_at.filter(|when| Some(*when) != prior_restart) {
                logger.log(LogEvent::Decision {
                    topic: "renderer.restart".into(),
                    chosen: format!(
                        "restart {process_id} in {} ms",
                        restart.saturating_duration_since(Instant::now()).as_millis()
                    ),
                    because: supervisor
                        .last_exit
                        .clone()
                        .unwrap_or_else(|| "renderer exited during capture".into()),
                });
            }
            let pid = supervisor.pid();
            {
                let mut adapters = gpu.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(adapter) = &supervisor.gpu {
                    adapters.insert(process_id.clone(), adapter.clone());
                } else {
                    adapters.remove(&process_id);
                }
            }
            if process.pid != pid {
                process.started_at = pid.map(|_| crate::runtime::time_text(SystemTime::now()));
                if let Some(pid) = pid {
                    logger.log(LogEvent::ProcessSpawned {
                        role: "renderer".into(),
                        id: process_id.clone(),
                        pid,
                    });
                }
            }
            let previous = process.state;
            process.state = match supervisor.state {
                RendererState::Ready(_) => SupervisedProcessState::Running,
                RendererState::Starting => SupervisedProcessState::Restarting,
                RendererState::BuildMismatch | RendererState::Unavailable(_) => {
                    SupervisedProcessState::Failed
                }
                RendererState::Stopped => SupervisedProcessState::Stopped,
            };
            process.pid = pid;
            process.restarts = supervisor.starts.saturating_sub(1);
            process.last_exit.clone_from(&supervisor.last_exit);
            publish(&process);
            if process.state == SupervisedProcessState::Failed && process.state != previous {
                log_unavailable(
                    logger.as_ref(),
                    process.last_exit.as_deref().unwrap_or("renderer unavailable"),
                );
            }
            match commands.try_recv() {
                Ok(()) => {
                    process.state = SupervisedProcessState::Restarting;
                    publish(&process);
                    supervisor.shutdown(2_000);
                    supervisor.crashes.clear();
                    supervisor.try_start(5_000);
                    continue;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    supervisor.shutdown(2_000);
                    gpu.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&process_id);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if process.state != SupervisedProcessState::Running
                && status
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .values()
                    .any(|process| process.state == SupervisedProcessState::Running)
            {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let job = jobs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .recv_timeout(Duration::from_millis(50));
            if let Ok(job) = job {
                if !job.reply.is_closed() {
                    let result = supervise_render(&mut supervisor, next_id, &job);
                    if let Ok(rendered) = &result {
                        job.metric.complete(&rendered.output);
                    }
                    if matches!(result, Err(RenderFailure::DeviceLost)) {
                        logger.log(LogEvent::ProcessWarning {
                            code: RENDER_DEVICE_LOST.into(),
                            subject: Some(process_id.clone()),
                            message: "camera device lost during capture; recreating the Vulkan device".into(),
                        });
                    }
                    let _ = job.reply.send(result);
                    next_id = next_id.wrapping_add(1).max(1);
                }
            }
        }
    }
}

fn supervise_render(
    supervisor: &mut RendererSupervisor,
    id: u64,
    job: &RenderJob,
) -> Result<RenderResult, RenderFailure> {
    if job.deadline <= Instant::now() {
        return Err(RenderFailure::Expired);
    }
    let result = render_on(supervisor, id, job);
    if result.is_err() {
        supervisor.render_store = Weak::new();
    }
    // Expiration may leave an older reply on the stream. Replace the process before accepting another job.
    if matches!(result, Err(RenderFailure::Expired)) {
        supervisor.kill_child();
    }
    result
}

fn render_on(
    supervisor: &mut RendererSupervisor,
    id: u64,
    job: &RenderJob,
) -> Result<RenderResult, RenderFailure> {
    use bench_wire::{channel::OwnedReceived, memfd};
    use std::os::fd::AsRawFd;
    let worker_pid = match supervisor.state {
        RendererState::Ready(pid) => pid,
        RendererState::Starting => return Err(RenderFailure::Restarting),
        _ => return Err(RenderFailure::Unavailable),
    };
    let remaining = job.deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(RenderFailure::Expired);
    }
    let channel = supervisor.channel.as_ref().ok_or(RenderFailure::Restarting)?;
    let json = serde_json::to_vec(&job.input).map_err(|error| RenderFailure::Failed(error.to_string()))?;
    let payload =
        memfd::seal(c"sb-camera-input", &json).map_err(|error| RenderFailure::Failed(error.to_string()))?;
    if let Some(store) = &job.store {
        let current = Arc::downgrade(store);
        if !current.ptr_eq(&supervisor.render_store) {
            send_store(channel, id, store)?;
            supervisor.render_store = current;
        }
    }
    send_render(channel, id, &MainToRenderer::Render, &[payload.as_raw_fd()])?;
    let elapsed = job.deadline.saturating_duration_since(Instant::now());
    match channel.recv_owned::<RendererToMain>(elapsed.as_millis().clamp(1, i32::MAX as u128) as i32) {
        OwnedReceived::Message { header, message: RendererToMain::RenderReply(Ok(output)), fds }
            if header.request_id == id =>
        {
            let [fd] = <[_; 1]>::try_from(fds).map_err(|_| {
                RenderFailure::Failed("renderer sent an invalid output descriptor count".into())
            })?;
            let bytes = memfd::map(fd, 256 * 1024 * 1024)
                .map(axum::body::Bytes::from_owner)
                .map_err(|error| RenderFailure::Failed(error.to_string()))?;
            if output.ends.len() != job.input.outputs.len()
                || output.ends.last() != Some(&(bytes.len() as u64))
                || output.ends.windows(2).any(|offset| offset[0] > offset[1])
            {
                return Err(RenderFailure::Failed("renderer sent invalid output offsets".into()));
            }
            Ok(RenderResult { output: *output, bytes, worker_pid })
        }
        OwnedReceived::Message { header, message: RendererToMain::RenderReply(Err(reason)), .. }
            if header.request_id == id =>
        {
            if reason == "camera device lost" {
                Err(RenderFailure::DeviceLost)
            } else {
                Err(RenderFailure::Failed(reason))
            }
        }
        OwnedReceived::Timeout => Err(RenderFailure::Expired),
        OwnedReceived::Message { message: RendererToMain::Exiting { .. }, .. } | OwnedReceived::Closed => {
            Err(RenderFailure::Restarting)
        }
        _ => Err(RenderFailure::Failed("unexpected camera response".into())),
    }
}

fn send_render(
    channel: &ControlChannel,
    id: u64,
    request: &MainToRenderer,
    fds: &[std::os::fd::RawFd],
) -> Result<(), RenderFailure> {
    match channel.try_send_with_fds(id, request, fds) {
        Ok(true) => Ok(()),
        Ok(false) => Err(RenderFailure::QueueFull),
        Err(_) => Err(RenderFailure::Restarting),
    }
}

fn send_store(channel: &ControlChannel, id: u64, store: &StoreDescriptors) -> Result<(), RenderFailure> {
    use bench_wire::channel::MAX_DESCRIPTORS;
    use bench_wire::ipc::TileStoreAnnounce;
    use std::os::fd::AsRawFd;
    let announce = |directory, segments: &[(u16, std::os::fd::OwnedFd)]| {
        let mut descriptors = Vec::new();
        if directory {
            descriptors.extend([store.directory.as_raw_fd(), store.slots.as_raw_fd()]);
        }
        descriptors.extend(segments.iter().map(|(_, fd)| fd.as_raw_fd()));
        let announcement = MainToRenderer::TileStore(TileStoreAnnounce {
            store_id: store.id,
            workpiece_epoch: store.epoch,
            directory,
            slots: directory,
            segments: segments.iter().map(|(index, _)| *index).collect(),
        });
        send_render(channel, id, &announcement, &descriptors)
    };
    let (first, rest) = store.segments.split_at(store.segments.len().min(MAX_DESCRIPTORS - 2));
    announce(true, first)?;
    for segment in rest.chunks(MAX_DESCRIPTORS) {
        announce(false, segment)?;
    }
    Ok(())
}

fn log_unavailable(logger: &dyn BenchLogger, message: &str) {
    logger.log(LogEvent::ProcessWarning {
        code: SERVER_RENDER_UNAVAILABLE.into(),
        subject: Some("renderer".into()),
        message: message.into(),
    });
}

/// State of the renderer as main sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendererState {
    /// Handshake done; the child's pid.
    Ready(u32),
    /// Child started but the handshake is not complete.
    Starting,
    /// Child said its build id differs; it was stopped and will not be restarted.
    BuildMismatch,
    /// Crash loop: not restarted. Carries the warning code to raise.
    Unavailable(&'static str),
    /// Stopped on request.
    Stopped,
}

/// One renderer child with its control channel and crash history.
pub struct RendererSupervisor {
    binary: String,
    envs: Vec<(String, String)>,
    backend: String,
    child: Option<Child>,
    channel: Option<ControlChannel>,
    render_store: Weak<StoreDescriptors>,
    crashes: Vec<Instant>,
    max_restarts: usize,
    window: Duration,
    /// Current state.
    pub state: RendererState,
    /// Times the child was started (first start included).
    pub starts: u32,
    last_exit: Option<String>,
    gpu: Option<GpuInfo>,
    restart_at: Option<Instant>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_reaps_child_that_acknowledges_but_keeps_running() {
        let (channel, peer) = ControlChannel::pair().unwrap();
        peer.send(0, &RendererToMain::Exiting { reason: "shutdown".into() }, &[]).unwrap();
        let mut child = Some(Command::new("/bin/sleep").arg("10").spawn().unwrap());
        let started = Instant::now();
        assert!(!shutdown_child(
            &mut child,
            Some(&channel),
            &MainToRenderer::Shutdown { deadline_ms: 100 },
            |message: &RendererToMain| matches!(message, RendererToMain::Exiting { .. }),
            100,
        ));
        assert!(child.is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
