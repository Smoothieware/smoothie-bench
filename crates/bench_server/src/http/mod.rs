//! The HTTP and WebSocket API of the main process, M3 slice (plan 03 step 3.12, plan 04, spec 06).
//!
//! Routes live under `/api/v1`. A middleware stamps every response with `X-Bench-Api-Version` and
//! `X-Request-Id`, turns every error into the spec 06 body, and answers CORS for the configured development
//! origin only. Handlers read published snapshots and files; they never lock simulation state.
mod about;
pub mod board_access;
mod board_files;
mod board_image;
mod board_lifecycle;
mod board_network;
mod board_sd;
mod boards;
mod builder;
mod cameras;
mod compatibility;
mod compression;
pub mod definition_files;
pub mod definition_writes;
pub mod definitions;
mod design;
mod design_catalogue;
mod inspection;
pub mod error;
pub mod health;
pub mod jobs;
pub mod machine;
pub mod materials;
mod openapi;
mod pace;
pub mod recordings;
pub mod resolution;
pub mod session;
mod settings;
mod static_ui;
mod stock_upload;
mod stream;
mod surfaces;
pub mod system;
mod templates;
mod tile_batch;
pub mod tools;
mod transport;
pub mod workpiece;
mod workshop_holds;
mod workshop_poses;
mod workshop_rack;
mod workshops;
pub mod ws;
mod ws_global;
mod ws_inputs;

use crate::board_store::BoardStore;
use crate::definition_bundle::MAX_MESH_BYTES;
use crate::definition_library::DefinitionLibrary;
use crate::runtime::FleetRuntime;
use crate::user_materials::MaterialStore;
use crate::user_tools::ToolStore;
use axum::extract::{DefaultBodyLimit, MatchedPath};
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use bench_types::api::API_VERSION;
use bench_types::BenchLogger;
use session::SessionRegistry;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;
pub use transport::serve;
use workpiece as wp;

/// API settings.
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// The configuration file's settings.
    pub settings: Arc<crate::settings::Settings>,
    /// Data directory (`machines/`, `fleet/`).
    pub data_dir: PathBuf,
    /// The port the API listens on (board redirects may not use it).
    pub api_port: Option<u16>,
    /// Default HTTP port of board 0.
    pub board_port_base: u16,
    /// Directory of the built UI served by the main process (`None`: the API only).
    pub ui_dir: Option<PathBuf>,
    /// Directory of the built smoothie-control web app served under `/control/` (`None`: not staged).
    pub control_dir: Option<PathBuf>,
    /// The one origin allowed by CORS (the Vite dev server), if any.
    pub dev_origin: Option<String>,
    /// Outbound WebSocket queue per connection, in messages.
    pub ws_queue: usize,
    /// A connection whose queue stays full (or whose send stays blocked) this long is closed with 4008.
    pub ws_slow_timeout: Duration,
    /// Time allowed for the client's `hello`.
    pub ws_hello_timeout: Duration,
    /// Most subscriptions per connection.
    pub ws_max_subscriptions: usize,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            settings: Arc::default(),
            data_dir: PathBuf::from("."),
            api_port: None,
            board_port_base: bench_boards::ports::DEFAULT_PORT_BASE,
            ui_dir: None,
            control_dir: None,
            dev_origin: None,
            ws_queue: 64,
            ws_slow_timeout: Duration::from_secs(10),
            ws_hello_timeout: Duration::from_secs(5),
            ws_max_subscriptions: 32,
        }
    }
}

/// Shared state of the API.
pub struct AppState {
    /// Settings.
    pub config: ApiConfig,
    /// The recordings folder.
    pub recordings: crate::recording_store::RecordingStore,
    /// Memory and processor samples.
    pub sampler: crate::process_sampler::ProcessSampler,
    /// Process start.
    pub started: Instant,
    /// Running sessions.
    pub sessions: SessionRegistry,
    /// The running boards and the sessions started for them.
    pub runtime: FleetRuntime,
    /// Latest renderer lifecycle status, published by its supervisor.
    pub renderer: crate::supervise::RendererStatus,
    /// GPU capabilities reported by the active renderer.
    pub renderer_gpu: crate::supervise::RendererGpu,
    /// Render transport established by the supervised renderer worker.
    pub render_queue: std::sync::Mutex<Option<crate::supervise::RenderQueue>>,
    camera_state: cameras::CameraState,
    catalogue_body: std::sync::OnceLock<serde_json::Result<design_catalogue::Encoded>>,
    design_catalogue: Result<bench_design::Catalogue, Vec<bench_design::CatalogueIssue>>,
    /// Coalesced operator restart requests for the renderer.
    pub renderer_restart: std::sync::Mutex<crate::supervise::RendererRestarts>,
    /// Board files as last checked.
    pub checked_files: crate::board_watch::CheckedFiles,
    /// Stored board definitions.
    pub boards: BoardStore,
    /// Stored machine definitions.
    pub library: Arc<DefinitionLibrary>,
    /// Edits of the user tool file.
    pub tools: ToolStore,
    /// Edits of the user material file.
    pub materials: MaterialStore,
    /// The workshops (plan 20).
    pub workshops: crate::workshops::WorkshopService,
    /// Log sink.
    pub logger: Arc<dyn BenchLogger>,
    /// Background jobs (resample).
    pub jobs: jobs::JobRegistry,
    /// Last view-hint `seq` per client.
    pub view_hints: jobs::ViewHintSeq,
    /// Counters of the metrics route.
    pub counters: Arc<crate::metrics::Counters>,
    surfaces: surfaces::SurfaceJobs,
    requests: AtomicU64,
    connections: AtomicU64,
    closing: watch::Sender<bool>,
    sockets: watch::Sender<usize>,
}

/// The state as handlers receive it.
pub type Shared = Arc<AppState>;

impl AppState {
    /// New state with no sessions.
    pub fn new(config: ApiConfig, logger: Arc<dyn BenchLogger>) -> Shared {
        let library = Arc::new(DefinitionLibrary::new(config.data_dir.clone()));
        let design_catalogue = bench_design::Catalogue::load(&config.data_dir);
        Arc::new(Self {
            library: Arc::clone(&library),
            recordings: crate::recording_store::RecordingStore::new(&config.data_dir),
            runtime: FleetRuntime::with_library(
                config.data_dir.clone(),
                Arc::clone(&logger),
                library,
                Arc::clone(&config.settings),
            ),
            renderer: crate::supervise::RendererStatus::default(),
            renderer_gpu: crate::supervise::RendererGpu::default(),
            renderer_restart: std::sync::Mutex::default(),
            render_queue: std::sync::Mutex::new(None),
            camera_state: cameras::CameraState::default(),
            catalogue_body: std::sync::OnceLock::new(),
            design_catalogue,
            checked_files: crate::board_watch::CheckedFiles::default(),
            boards: BoardStore::new(&config.data_dir),
            tools: ToolStore::default(),
            materials: MaterialStore::default(),
            workshops: crate::workshops::WorkshopService::new(&config.data_dir),
            config,
            started: Instant::now(),
            sampler: crate::process_sampler::ProcessSampler::default(),
            sessions: SessionRegistry::default(),
            logger,
            jobs: jobs::JobRegistry::default(),
            view_hints: jobs::ViewHintSeq::default(),
            counters: Arc::default(),
            surfaces: surfaces::SurfaceJobs::default(),
            requests: AtomicU64::new(0),
            connections: AtomicU64::new(0),
            closing: watch::channel(false).0,
            sockets: watch::channel(0).0,
        })
    }

    /// Next WebSocket connection id.
    fn next_connection(&self) -> String {
        format!("c{}", self.connections.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// Asks every WebSocket connection to close (server shutdown).
    pub fn close_connections(&self) {
        self.closing.send_replace(true);
    }

    /// Requests the common graceful shutdown path. Returns true for the first request.
    pub fn request_shutdown(&self, reason: &str) -> bool {
        if self.closing.send_if_modified(|closing| {
            let first = !*closing;
            *closing = true;
            first
        }) {
            self.logger.log(bench_types::LogEvent::ShutdownRequested { reason: reason.into() });
            return true;
        }
        false
    }
}

/// The router with every M3 route and the stamping middleware.
pub fn router(state: Shared) -> Router {
    let api = if state.config.settings.allows_shutdown_endpoint() {
        Router::new().route("/server/shutdown", post(shutdown))
    } else {
        Router::new()
    };
    let api = api
        .route("/health", get(health::health))
        .route("/openapi.json", get(openapi::serve))
        .route("/version", get(about::version))
        .route("/metrics", get(about::metrics))
        .route("/firmware", get(board_lifecycle::firmware))
        .route("/setup_status", get(system::setup_status))
        .route("/bind_addresses", get(system::bind_addresses))
        .route("/settings", get(settings::get).patch(settings::patch))
        .route("/processes", get(system::list))
        .route("/processes/:id", get(system::get))
        .route("/processes/:id/restart", post(system::restart))
        .route("/tools", get(tools::list))
        .route("/tools/export", get(tools::export))
        .route("/tools/import", post(tools::import))
        .route("/tools/:id", get(tools::get).put(tools::put).delete(tools::delete))
        .route("/materials", get(materials::list))
        .route("/materials/:id", get(materials::get).put(materials::put).delete(materials::delete))
        .route(
            "/recordings",
            get(recordings::list).post(recordings::upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/recordings/:id", get(recordings::get).patch(recordings::rename).delete(recordings::delete))
        .route("/recordings/:id/download", get(recordings::download))
        .route("/recordings/:id/events.jsonl", get(recordings::events))
        .route("/sessions/:id/recording", get(recordings::session_status).post(recordings::session_record))
        .route("/sessions", get(session::list).post(session::create))
        .route("/sessions/:id", get(session::get).delete(session::delete))
        .route("/sessions/:id/state", get(machine::state))
        .route("/sessions/:id/warnings", get(machine::warning_history))
        .route(
            "/sessions/:id/probe_results",
            get(machine::probe_results).delete(machine::clear_probe_results),
        )
        .route("/sessions/:id/probe_results/summary", get(machine::probe_summary))
        .route("/sessions/:id/probe_results.csv", get(machine::probe_results_csv))
        .route("/sessions/:id/probe_pacing", axum::routing::put(machine::set_probe_pacing))
        .route("/sessions/:id/inputs", get(machine::driven_inputs))
        .route(
            "/sessions/:id/inputs/:board/:pin",
            axum::routing::put(machine::force_input).delete(machine::release_input),
        )
        .route(
            "/sessions/:id/inputs/:board/:pin/firmware_idle",
            axum::routing::put(machine::firmware_idle_input),
        )
        .route("/sessions/:id/state/history", get(machine::history))
        .route("/sessions/:id/state/path", get(machine::tool_path))
        .route("/sessions/:id/kinematic_tree", get(machine::kinematic_tree))
        .route("/sessions/:id/machine_definition", get(machine::machine_definition))
        .route("/sessions/:id/stream", get(stream::get))
        .route("/sessions/:id/playback", get(session::get_playback).post(session::set_playback))
        .route("/sessions/:id/playback/density", get(machine::playback_density))
        .route("/sessions/:id/compatibility", get(compatibility::session_report))
        .route("/sessions/:id/compatibility/acknowledge", post(compatibility::session_acknowledge))
        .route("/sessions/:id/reset", post(session::reset))
        .route("/sessions/:id/keep_workpiece", post(session::keep_workpiece))
        .route("/sessions/:id/extruders/:extruder/spool", post(session::replace_spool))
        .route("/sessions/:id/tool", post(session::load_tool))
        .route("/sessions/:id/reload_definition", post(session::reload_definition))
        .route(
            "/sessions/:id/workpieces",
            get(wp::list)
                .post(wp::create)
                .layer(DefaultBodyLimit::max(stock_upload::MAX_STOCK_FILE_BYTES + 1024 * 1024)),
        )
        .route("/sessions/:id/workpieces/:wid", get(wp::get).patch(wp::patch).delete(wp::delete))
        .route("/sessions/:id/workpieces/:wid/reset", post(wp::reset))
        .route("/sessions/:id/workpieces/:wid/stats", get(wp::stats))
        .route("/sessions/:id/workpieces/:wid/remove_body", post(wp::remove_body))
        .route("/sessions/:id/workpieces/:wid/tiles", get(wp::tiles))
        .route("/sessions/:id/workpieces/:wid/tiles:batch", post(tile_batch::fetch))
        .route("/sessions/:id/workpieces/:wid/tiles/:axis/:level/:u/:v/:w", get(wp::tile))
        .route("/sessions/:id/workpieces/:wid/tiles/:axis/:level/:u/:v/:w/heightfield", get(wp::heightfield))
        .route("/sessions/:id/workpieces/:wid/tiles/:axis/:level/:u/:v/:w/mesh", get(surfaces::tile_mesh))
        .route("/sessions/:id/workpieces/:wid/surface/mesh", get(surfaces::region_mesh))
        .route("/sessions/:id/workpieces/:wid/surface/heightfield", get(surfaces::region_heightfield))
        .route("/sessions/:id/workpieces/:wid/journal", get(wp::journal))
        .route("/sessions/:id/workpieces/:wid/export", get(wp::export))
        .route("/sessions/:id/workpieces/:wid/material_bounds", get(wp::material_bounds))
        .route("/sessions/:id/workpieces/:wid/layers/plotter", get(wp::plotter_layer))
        .route("/sessions/:id/workpieces/:wid/layers/dose", get(wp::dose_layer))
        .route("/sessions/:id/workpieces/:wid/inspection/section", get(inspection::section))
        .route("/sessions/:id/workpieces/:wid/inspection/baseline", get(inspection::baseline))
        .route("/sessions/:id/workpieces/:wid/inspection/classification", post(inspection::classification))
        .route("/sessions/:id/workpieces/:wid/inspection/trace", get(inspection::trace))
        .route(
            "/workpieces/estimate",
            post(wp::estimate).layer(DefaultBodyLimit::max(stock_upload::MAX_STOCK_FILE_BYTES + 1024 * 1024)),
        )
        .route("/sessions/:id/workpieces/:wid/resolution", get(resolution::get).put(resolution::put))
        .route("/sessions/:id/workpieces/:wid/pins", post(resolution::pin))
        .route("/sessions/:id/workpieces/:wid/pins/:pin_id", axum::routing::delete(resolution::unpin))
        .route("/sessions/:id/workpieces/:wid/request_level", post(resolution::request_level))
        .route("/sessions/:id/workpieces/:wid/resample", post(resolution::resample))
        .route("/sessions/:id/view_hint", post(resolution::view_hint))
        .route("/sessions/:id/pace", get(pace::get))
        .route("/sessions/:id/pace/resume_now", post(pace::resume_now))
        .route("/sessions/:id/flow", get(resolution::flow).post(resolution::flow_action))
        .route("/jobs", get(jobs::list))
        .route("/jobs/:job_id", get(jobs::get).delete(jobs::cancel))
        .route("/machines/:id/cameras", get(cameras::list).post(cameras::create))
        .route("/machines/:id/cameras/preview", post(cameras::preview))
        .route(
            "/machines/:id/cameras/:camera",
            get(cameras::get).put(cameras::replace).delete(cameras::delete),
        )
        .route("/machines/:id/cameras/:camera/:output", get(cameras::image).post(cameras::render_post))
        .route("/machines/:id/scene.json", get(cameras::scene))
        .route("/machines", get(definitions::list_machines).post(definition_writes::create))
        .route("/machines/templates", get(templates::list))
        .route("/workshops", get(workshops::list).post(workshops::create))
        .route("/workshops/:id", get(workshops::get).delete(workshops::delete))
        .route("/workshops/:id/commands", post(workshops::commands))
        .route("/workshops/:id/check", post(workshops::check))
        .route("/workshops/:id/parts/:item/keep", post(wp::keep_part))
        .route("/workshops/:id/parts/:item/restore", post(wp::restore_part))
        .route("/workshops/:id/undo", post(workshops::undo))
        .route("/workshops/:id/redo", post(workshops::redo))
        .route("/shop/catalogue", get(workshops::shop_catalogue))
        .route("/design/catalogue", get(design_catalogue::list))
        .route("/design/catalogue/assets/:id", get(design_catalogue::asset))
        .route("/design/evaluate", post(design::evaluate))
        .route("/design/infer", post(design::infer))
        .route("/design/presets", get(design::examples))
        .route("/design/presets/router", get(design::starter))
        .route("/design/solve/layout", post(design::solve_layout))
        .route("/design/solve/heights", post(design::solve_heights))
        .route("/design/solve/axis", post(design::solve_axis))
        .route("/design/solve/pins", post(design::solve_pins))
        .route("/machines/:id/design_merge_preview", post(design::merge_preview))
        .route(
            "/machines/:id/design_advice",
            get(design::saved_advice::get).put(design::saved_advice::update),
        )
        .route("/machines/:id/from_design", post(design::write))
        .route("/machines/templates/:template_id/thumbnail.png", get(templates::thumbnail))
        .route("/machines/preview/kinematic_tree", post(builder::preview_tree))
        .route("/machines/pin_catalog", get(builder::pin_catalog))
        .route("/machines/:id/kinematic_tree", get(builder::stored_tree))
        .route("/machines/:id/save_as_template", post(templates::save))
        .route("/machines/from_config", post(builder::from_config))
        .route("/machines/schema", get(definition_files::schema))
        .route("/machines/suggest_slot_layout", post(definition_files::slot_layout))
        .route(
            "/machines/import",
            post(definition_files::import).layer(DefaultBodyLimit::max(MAX_MESH_BYTES + 1024 * 1024)),
        )
        .route(
            "/machines/import/preview",
            post(definition_files::preview).layer(DefaultBodyLimit::max(MAX_MESH_BYTES + 1024 * 1024)),
        )
        .route(
            "/machines/:id/meshes",
            post(definition_files::upload_mesh).layer(DefaultBodyLimit::max(MAX_MESH_BYTES)),
        )
        .route("/machines/:id/meshes/:mesh_id", get(definition_files::mesh))
        .route("/machines/:id/bundle", get(definition_files::export))
        .route("/machines/from_template", post(definition_writes::from_template))
        .route("/machines/validate", post(definition_writes::check_body))
        .route("/machines/workspace", post(definition_writes::workspace))
        .route("/machines/export_toml", post(definition_writes::export_unsaved))
        .route(
            "/machines/:id",
            get(definitions::get_machine)
                .put(definition_writes::replace)
                .patch(definition_writes::patch)
                .delete(definition_writes::delete),
        )
        .route("/machines/:id/footprint", get(definitions::get_footprint))
        .route("/machines/:id/duplicate", post(definition_writes::duplicate))
        .route("/machines/:id/export", get(definition_writes::export))
        .route("/boards", get(boards::list).post(boards::create))
        .route("/boards/validate_ports", post(boards::validate))
        .route("/boards/:id/network", get(board_network::network))
        .route("/boards/:id/declarations", get(boards::declarations))
        .route(
            "/boards/:id",
            get(boards::get_board).put(boards::replace).patch(boards::patch).delete(boards::remove),
        )
        .route("/boards/:id/status", get(boards::status))
        .route("/boards/:id/sd/files", get(board_sd::list))
        .route(
            "/boards/:id/sd/files/*path",
            get(board_sd::read)
                .put(board_sd::write)
                .delete(board_sd::delete)
                .layer(DefaultBodyLimit::max(board_sd::MAX_FILE_BYTES)),
        )
        .route("/boards/:id/sd/directories", post(board_sd::make_directory))
        .route(
            "/boards/:id/sd/upload",
            post(board_image::upload).layer(DefaultBodyLimit::max(board_sd::MAX_FILE_BYTES)),
        )
        .route("/boards/:id/sd/image", get(board_image::info).post(board_image::create))
        // The handler caps the upload itself while streaming it to disk.
        .route("/boards/:id/sd/image/attach", post(board_image::attach).layer(DefaultBodyLimit::disable()))
        .route("/boards/:id/sd/image/extract", post(board_image::extract))
        .route("/boards/:id/sd/image/download", get(board_image::download))
        .route("/boards/:id/start", post(board_lifecycle::start))
        .route("/boards/:id/stop", post(board_lifecycle::stop))
        .route("/boards/:id/restart", post(board_lifecycle::restart))
        .route("/boards/:id/firmware_log", get(board_lifecycle::firmware_log))
        .route("/boards/:id/ports", get(boards::ports).put(boards::set_ports))
        .route("/boards/:id/config", get(definitions::board_config).put(board_files::put_config))
        .route("/boards/:id/config/diff", post(compatibility::diff))
        .route("/boards/:id/compatibility/acknowledge", post(compatibility::acknowledge))
        .route("/boards/:id/config/generate", post(board_files::generate_config_route))
        .route("/boards/:id/config/backups", get(board_files::backups))
        .route("/boards/:id/config/restore", post(board_files::restore))
        .route("/boards/:id/simulation_ini/generate", post(board_files::generate_simulation_route))
        .route("/boards/:id/compatibility", get(compatibility::report))
        .route("/boards/:id/compatibility/check", post(compatibility::check))
        .route("/boards/:id/compatibility/preview_fix", post(compatibility::preview_fix))
        .route("/boards/:id/compatibility/apply_fix", post(compatibility::apply_fix))
        .route(
            "/boards/:id/simulation_ini",
            get(definitions::board_simulation_ini).put(board_files::put_simulation_ini),
        )
        .route("/ws", get(ws::upgrade))
        .route_layer(middleware::from_fn_with_state(Arc::clone(&state), count));
    Router::new()
        .nest("/api/v1", api)
        .fallback(static_ui::serve)
        .layer(middleware::from_fn_with_state(Arc::clone(&state), stamp))
        .layer(middleware::from_fn(compression::apply))
        .with_state(state)
}

async fn shutdown(State(state): State<Shared>) -> StatusCode {
    state.request_shutdown("HTTP endpoint");
    StatusCode::ACCEPTED
}

const CORS_METHODS: &str = "GET, POST, PUT, PATCH, DELETE, OPTIONS";
const CORS_HEADERS: &str = "content-type, if-match, if-none-match";
const CORS_EXPOSE: &str = concat!(
    "x-request-id, x-bench-api-version, etag, x-snapshot-id, x-sim-time-us, retry-after, ",
    "x-render-backend, x-render-ms, x-workpiece-epoch, x-workpiece-versions, x-workpiece-stable, ",
    "x-level-min, x-level-max, x-resolution-complete, x-segmentation-legend, ",
    "x-render-tile-cache-hits, x-render-tile-bytes-copied, x-render-mesh-cache-hit",
);

/// Counts answered requests by route pattern, so that identifiers do not make a counter each.
async fn count(State(state): State<Shared>, matched: MatchedPath, request: Request, next: Next) -> Response {
    let response = next.run(request).await;
    state.counters.request(matched.as_str(), response.status().as_u16());
    response
}

/// Request id, API version, error bodies and CORS for every response.
async fn stamp(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let request_id = format!("req_{:06}", state.requests.fetch_add(1, Ordering::Relaxed) + 1);
    let allowed = request
        .headers()
        .get(header::ORIGIN)
        .filter(|origin| {
            state.config.dev_origin.as_deref().is_some_and(|dev| origin.as_bytes() == dev.as_bytes())
        })
        .cloned();
    let response = if request.method() == Method::OPTIONS && allowed.is_some() {
        StatusCode::NO_CONTENT.into_response()
    } else if *state.closing.borrow() {
        error::ApiError::simulator_unavailable("the server is shutting down").into_response()
    } else {
        next.run(request).await
    };
    let mut response = error::finish(response, &request_id).await;
    let headers = response.headers_mut();
    headers.insert("x-bench-api-version", HeaderValue::from(API_VERSION));
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        headers.insert("x-request-id", value);
    }
    if let Some(origin) = allowed {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.append(header::VARY, HeaderValue::from_static("origin"));
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static(CORS_METHODS));
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static(CORS_HEADERS));
        headers.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue::from_static(CORS_EXPOSE));
    }
    response
}
