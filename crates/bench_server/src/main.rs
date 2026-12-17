//! The `smoothie-bench` main process: the HTTP and WebSocket API (M2 slice). `--simulate <machine_id>` also
//! starts that machine's simulator and registers its live session; `--board` adds one real firmware board on the
//! machine's generated card (or a `fleet/board0/board.toml` with `autostart` does, spec 06 6.6), `--replay`
//! feeds a recording instead.
use bench_server::http::{self, ApiConfig, AppState, Shared};
use bench_server::live::{self, LiveSession, Source};
use bench_server::live_board::{board_definition, fleet_root, prepare_card};
use bench_server::runtime::{RuntimeOptions, StartContext};
use bench_server::settings::Settings;
use bench_server::terminal_log::TerminalLogger;
use bench_types::{BenchLogger, LogEvent};
use clap::Parser;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod shutdown;

/// Command line.
#[derive(Debug, Parser)]
#[command(name = "smoothie-bench", version, about = "Simulated Smoothieboards and machines")]
struct Args {
    /// Listen address.
    #[arg(long)]
    bind: Option<String>,
    /// Listen port.
    #[arg(long)]
    port: Option<u16>,
    /// Data directory (default `$XDG_DATA_HOME/smoothie-bench`, else `~/.local/share/smoothie-bench`).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Configuration file (default `~/.config/smoothie-bench/smoothie-bench.toml`; missing means defaults).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Origin allowed by CORS (the UI development server), for example `http://localhost:5173`.
    #[arg(long)]
    dev_origin: Option<String>,
    /// Directory of the built UI to serve at `/` (default: `ui/dist` next to the executable or in the working
    /// directory when it holds an `index.html`; `--no-ui` serves the API only).
    #[arg(long, conflicts_with = "no_ui")]
    ui_dir: Option<PathBuf>,
    /// Serve the API only.
    #[arg(long)]
    no_ui: bool,
    /// Start the simulator of this machine (`<data_dir>/machines/<id>.toml`).
    #[arg(long)]
    simulate: Option<String>,
    /// Simulator executable (default: `smoothie-bench-sim` next to this executable).
    #[arg(long)]
    simulator_binary: Option<PathBuf>,
    /// Select a hardware, Mesa software, automatic or disabled renderer.
    #[arg(long, value_parser = ["auto", "gpu", "software", "off"])]
    render: Option<String>,
    /// Number of independent renderer processes sharing the request queue.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=8))]
    render_workers: Option<u8>,
    /// Renderer executable (default: `smoothie-bench-render` next to this executable).
    #[arg(long)]
    renderer_binary: Option<PathBuf>,
    /// With `--simulate`: start one real firmware board (board0) for the machine; an empty card gets the
    /// generated `config.ini` and `simulation.ini`.
    #[arg(long, requires = "simulate", conflicts_with = "replay")]
    board: bool,
    /// Host HTTP port of board0; its WebSocket port is the next one.
    #[arg(long)]
    board_port_base: Option<u16>,
    /// Firmware executable (default: `smoothie-bench-firmware` next to this executable).
    #[arg(long)]
    firmware: Option<PathBuf>,
    /// Start boards with a firmware whose build record does not match `firmware.lock` (development only).
    #[arg(long)]
    allow_unpinned_firmware: bool,
    /// With `--simulate`: replay this recording (`.sbrec` or `.rawrec.fixture`) as board0 instead of a board.
    #[arg(long, requires = "simulate")]
    replay: Option<PathBuf>,
    /// With `--replay`: feed the recording at this multiple of its recorded time (default: as fast as possible).
    #[arg(long, requires = "replay")]
    replay_speed: Option<f64>,
    /// Write each session's workpiece to this `.sbwp` file when the server stops (headless runs).
    #[arg(long)]
    save_workpiece_on_exit: Option<PathBuf>,
    /// With `--simulate`: create this workpiece (a JSON `WorkpieceCreate` body, spec 06 6.14) when the session
    /// starts.
    #[arg(long, requires = "simulate")]
    stock: Option<PathBuf>,
}

fn default_data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("smoothie-bench")
}

fn default_config_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("smoothie-bench/smoothie-bench.toml")
}

fn load_settings(path: Option<PathBuf>) -> Settings {
    let path = path.unwrap_or_else(default_config_path);
    let env: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    Settings::load(&path, &env).unwrap_or_else(|error| fail(&format!("configuration: {error}")))
}

/// The settings file and environment, with the command-line flags on top.
fn startup_settings(args: &Args) -> Settings {
    let mut settings = load_settings(args.config.clone());
    let path = |value: &PathBuf| serde_json::Value::from(value.to_string_lossy().into_owned());
    let flags = [
        ("api.bind", args.bind.clone().map(Into::into)),
        ("api.port", args.port.map(Into::into)),
        ("api.ui_dir", args.ui_dir.as_ref().map(path)),
        ("paths.data_dir", args.data_dir.as_ref().map(path)),
        ("boards.port_base", args.board_port_base.map(Into::into)),
        ("boards.firmware", args.firmware.as_ref().map(path)),
        ("boards.allow_unpinned_firmware", args.allow_unpinned_firmware.then_some(true.into())),
        ("render.backend", args.render.clone().map(Into::into)),
        ("render.processes", args.render_workers.map(Into::into)),
    ];
    for (key, value) in flags {
        if let Some(value) = value {
            settings.flag(key, value);
        }
    }
    settings
}

fn next_to_exe(args_value: Option<&PathBuf>, name: &str) -> PathBuf {
    args_value.cloned().unwrap_or_else(|| {
        std::env::current_exe().map_or_else(|_| PathBuf::from(name), |exe| exe.with_file_name(name))
    })
}

/// The UI directory to serve: the flag or setting, else `<exe dir>/ui` or `./ui/dist` when they hold an `index.html`.
fn find_ui_dir(args: &Args, settings: &Settings) -> Option<PathBuf> {
    if args.no_ui || !settings.is_on("api.serve_ui") {
        return None;
    }
    let configured = settings.text("api.ui_dir");
    if !configured.is_empty() {
        return Some(PathBuf::from(configured));
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|p| p.join("ui")));
    [beside, Some(PathBuf::from("ui/dist"))]
        .into_iter()
        .flatten()
        .find(|dir| dir.join("index.html").is_file())
}

/// The staged smoothie-control web app: `BENCH_CONTROL_DIR`, else `<exe dir>/control` or `./third_party/smoothie-control-dist`
/// when they hold an `index.html` (staged by `tools/stage_control.sh`).
fn find_control_dir() -> Option<PathBuf> {
    let configured = std::env::var_os("BENCH_CONTROL_DIR").map(PathBuf::from);
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|p| p.join("control")));
    [configured, beside, Some(PathBuf::from("third_party/smoothie-control-dist"))]
        .into_iter()
        .flatten()
        .find(|dir| dir.join("index.html").is_file())
}

fn fail(message: &str) -> ! {
    eprintln!("smoothie-bench: {message}");
    std::process::exit(2);
}

fn context(state: &Shared) -> StartContext<'_> {
    StartContext {
        boards: &state.boards,
        library: &state.library,
        registry: &state.sessions,
        api_port: state.config.api_port,
    }
}

/// `--board`: stores board0 for the machine (with the generated card when it is empty) and starts it.
fn start_board0(state: &Shared, data_dir: &Path, machine_id: &str, port_base: u16) -> Result<(), String> {
    let machine = state.library.read(machine_id).map_err(|e| e.to_string())?.definition;
    let board = board_definition(machine_id, port_base);
    let prepared = prepare_card(&fleet_root(data_dir), &machine, &board)?;
    state.logger.log(LogEvent::Decision {
        topic: "board.card".into(),
        chosen: if prepared.written.is_empty() {
            "kept the existing card".into()
        } else {
            format!("wrote {}", prepared.written.join(", "))
        },
        because: "spec 13.5: an empty card gets the files generated from the machine definition".into(),
    });
    state.runtime.start(&context(state), &board).map_err(|e| e.to_string())
}

/// Starts the boards marked `autostart`, in id order; a refusal is reported and the others still start.
fn autostart(state: &Shared) {
    let boards = match state.boards.list() {
        Ok(boards) => boards,
        Err(error) => return eprintln!("smoothie-bench: cannot list the boards: {error}"),
    };
    for board in boards.into_iter().filter(|b| b.autostart) {
        if let Err(error) = state.runtime.start(&context(state), &board) {
            eprintln!("smoothie-bench: cannot start {}: {error}", board.board_id.as_str());
        }
    }
}

#[tokio::main]
async fn main() {
    use tokio::signal::unix::{signal, SignalKind};

    let mut interrupt = signal(SignalKind::interrupt())
        .unwrap_or_else(|error| fail(&format!("cannot watch SIGINT: {error}")));
    let mut terminate = signal(SignalKind::terminate())
        .unwrap_or_else(|error| fail(&format!("cannot watch SIGTERM: {error}")));
    let args = Args::parse();
    let logger: Arc<dyn BenchLogger> = Arc::new(TerminalLogger);
    let settings = Arc::new(startup_settings(&args));
    let configured = |key: &str| Some(settings.text(key)).filter(|text| !text.is_empty()).map(PathBuf::from);
    let data_dir = configured("paths.data_dir").unwrap_or_else(default_data_dir);
    let (port, board_port_base) = (settings.number("api.port"), settings.number("boards.port_base"));
    let _root_lock = shutdown::lock_root(&data_dir)
        .unwrap_or_else(|error| fail(&format!("cannot lock {}: {error}", data_dir.display())));
    let config = ApiConfig {
        settings: Arc::clone(&settings),
        data_dir: data_dir.clone(),
        dev_origin: args.dev_origin.clone(),
        api_port: Some(port),
        board_port_base,
        ui_dir: find_ui_dir(&args, &settings),
        control_dir: find_control_dir(),
        ..ApiConfig::default()
    };
    let state = AppState::new(config, Arc::clone(&logger));
    let signal_state = Arc::clone(&state);
    let signals = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = interrupt.recv() => {}
                _ = terminate.recv() => {}
            }
            if !signal_state.request_shutdown("signal") {
                shutdown::force_exit();
            }
        }
    });
    let binary = next_to_exe(args.simulator_binary.as_ref(), "smoothie-bench-sim");
    let mut simulator_args = Vec::new();
    if let Some(stock) = &args.stock {
        let absolute = std::path::absolute(stock).unwrap_or_else(|_| stock.clone());
        simulator_args.push(format!("--stock={}", absolute.display()));
    }
    state.runtime.configure(RuntimeOptions {
        firmware: next_to_exe(configured("boards.firmware").as_ref(), "smoothie-bench-firmware"),
        simulator: binary.clone(),
        simulator_args: simulator_args.clone(),
        is_unpinned_allowed: settings.is_on("boards.allow_unpinned_firmware"),
        fastboard: next_to_exe(configured("boards.fastboard").as_ref(), "smoothie-bench-fastboard"),
    });
    if let Some(speed) = args.replay_speed {
        simulator_args.push(format!("--replay-speed={speed}"));
    }
    if state.config.settings.strict_compatibility() {
        simulator_args.push("--strict-compatibility=true".into());
    }
    simulator_args.push(format!("--on-board-restart={}", state.config.settings.on_board_restart()));
    simulator_args.push(format!("--resolution-defaults={}", state.config.settings.resolution_command()));
    simulator_args.push(format!("--flow-defaults={}", state.config.settings.flow_command()));
    let mut session: Option<LiveSession> = None;
    if args.board {
        if let Some(machine_id) = &args.simulate {
            if let Err(error) = start_board0(&state, &data_dir, machine_id, board_port_base) {
                fail(&format!("cannot start board0 of {machine_id}: {error}"));
            }
        }
    } else if let Some(machine_id) = &args.simulate {
        let source = args.replay.clone().map_or(Source::None, Source::Replay);
        match live::start(&data_dir, machine_id, &binary, &source, &simulator_args, Arc::clone(&logger)) {
            Ok(started) => {
                state.sessions.insert(started.handle.clone());
                session = Some(started);
            }
            Err(error) => fail(&format!("cannot start the live session of {machine_id}: {error}")),
        }
    }
    if args.simulate.is_none() && settings.is_on("boards.autostart") {
        autostart(&state);
    }
    if let Some(started) = &session {
        http::recordings::auto_start(&state, &started.handle.machine_id).await;
    }
    let address = format!("{}:{port}", settings.text("api.bind"));
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("smoothie-bench: cannot listen on {address}: {error}");
            std::process::exit(2);
        }
    };
    let local = listener.local_addr().map_or(address, |a: SocketAddr| a.to_string());
    let renderer_tasks = if settings.text("render.backend") == "off" {
        Vec::new()
    } else {
        let renderer = next_to_exe(args.renderer_binary.as_ref(), "smoothie-bench-render");
        let (restart_renderer, jobs, task) = bench_server::supervise::start_service(
            renderer,
            settings.text("render.backend"),
            u8::try_from(settings.number("render.processes")).unwrap_or(1),
            Arc::clone(&state.renderer),
            Arc::clone(&state.renderer_gpu),
            Arc::clone(&logger),
        );
        *state.renderer_restart.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = restart_renderer;
        *state.render_queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(jobs);
        task
    };
    logger.log(LogEvent::ApiListening { address: local, data_dir: data_dir.display().to_string() });
    let served = http::serve(listener, Arc::clone(&state), std::future::pending()).await;
    if let Some(path) = &args.save_workpiece_on_exit {
        let (written, problems) = http::workpiece::save_on_exit(&state, path).await;
        for file in written {
            eprintln!("smoothie-bench: saved workpiece to {}", file.display());
        }
        for problem in problems {
            eprintln!("smoothie-bench: cannot save workpiece: {problem}");
        }
    }
    let shutdown_state = Arc::clone(&state);
    let stopped = tokio::task::spawn_blocking(move || {
        shutdown_state.runtime.shutdown();
        if let Some(session) = session {
            session.stop_with_deadline(shutdown_state.config.settings.shutdown_deadlines().simulator_ms);
        }
    })
    .await;
    state.renderer_restart.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    state.render_queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    for renderer_task in renderer_tasks {
        if let Err(error) = renderer_task.await {
            eprintln!("smoothie-bench: renderer supervisor: {error}");
        }
    }
    signals.abort();
    logger.log(LogEvent::ShutdownComplete { uptime_s: state.started.elapsed().as_secs() });
    if let Err(error) = stopped {
        fail(&format!("shutdown worker: {error}"));
    }
    if let Err(error) = served {
        eprintln!("smoothie-bench: {error}");
        std::process::exit(1);
    }
}
