#![allow(clippy::format_collect, clippy::single_match_else, clippy::match_single_binding)]
//! The `smoothie-bench-cli` command line tool (firmware subcommands arrive with AB-04).
mod catalogue;
mod lockcheck;
mod package;
mod record;
mod sd;
mod types_export;

use clap::{Parser, Subcommand};
use std::time::Duration;

#[derive(Parser)]
#[command(version, about = "smoothie-bench command line tool")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert and verify machine definition documents offline.
    Package {
        #[command(subcommand)]
        command: package::Command,
    },
    /// Validate the machine-design component catalogue.
    Catalogue {
        #[command(subcommand)]
        command: catalogue::Command,
    },
    /// Create or extract an offline FAT32 SD card image.
    Sd {
        #[command(subcommand)]
        command: sd::Command,
    },
    /// Clone the pinned SmoothieV2 and FreeRTOS-Kernel into third_party/ at their locked commits.
    FirmwareFetch,
    /// Check third_party/ commits and out/firmware against firmware.lock.
    FirmwareVerify,
    /// Stage and compile the firmware through ni-build (runs scripts/firmware-build.sh).
    FirmwareBuild {
        /// Fresh scratch folder under /media/arthur/build.
        #[arg(long)]
        scratch: String,
    },
    /// Print the digests of closure.txt, recipe and provenance.json in the form firmware.lock records them.
    FirmwareDigests,
    /// Print the locked pins and the last build record.
    FirmwareInfo,
    /// Inspect a recording: header, entry counts, generations, truncation, footer.
    RecordInspect {
        /// The .sbrec file.
        file: String,
        /// Also print decoded events.
        #[arg(long)]
        events: bool,
        /// With --events, at most this many.
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Write the step-resolution log of a recording.
    RecordLog {
        /// The .sbrec file.
        file: String,
        /// Output path (stdout when omitted).
        #[arg(long)]
        out: Option<String>,
    },
    /// Replay a recording through the decoder and print a summary (counts, keyframes, event hash).
    Replay {
        /// The .sbrec file.
        file: String,
        /// fast, realtime or stepped.
        #[arg(long, default_value = "fast")]
        mode: String,
        /// Speed multiple for realtime (0.1 to 100).
        #[arg(long, default_value_t = 1.0)]
        speed: f64,
        /// Stop time for stepped, in simulated microseconds.
        #[arg(long)]
        until_us: Option<u64>,
        /// summary or events.
        #[arg(long, default_value = "summary")]
        print: String,
    },
    /// Compress a recording with zstd (all record commands also read .zst files).
    RecordCompress {
        /// The .sbrec file.
        file: String,
        /// Output path (default FILE.zst).
        #[arg(long)]
        out: Option<String>,
        /// zstd level.
        #[arg(long, default_value_t = 9)]
        level: i32,
    },
    /// Convert a plan 13 .rawrec fixture into an .sbrec file.
    Convert {
        /// The .rawrec file.
        input: String,
        /// The .sbrec file to write.
        output: String,
    },
    /// Print only the event hash of a recording (determinism checks).
    Hash {
        /// The .sbrec file.
        file: String,
    },
    /// Write the TypeScript bindings of the API contracts (--out DIR), or check a folder against them (--check DIR).
    ExportTypes {
        /// Folder to write (normally shared-types/generated).
        #[arg(long)]
        out: Option<String>,
        /// Folder to compare; exit 1 when it differs.
        #[arg(long)]
        check: Option<String>,
        /// Print every generated file as a JSON line instead of writing (for remote builds that cannot write here).
        #[arg(long)]
        emit: bool,
    },
    #[cfg(feature = "render-benchmark")]
    #[command(hide = true)]
    BenchRender {
        /// Production smoothie-bench-render binary from the same build.
        #[arg(long)]
        renderer: std::path::PathBuf,
        /// Vulkan adapter preference.
        #[arg(long, default_value = "software", value_parser = ["software", "auto", "gpu"])]
        backend: String,
        /// Timed captures at each size, after one warm-up capture.
        #[arg(long, default_value_t = 100)]
        samples: usize,
    },
    /// Boot one board and fetch GET / through its redirected HTTP port (smoke check).
    BoardSmoke {
        /// Absolute path of the firmware binary.
        #[arg(long)]
        firmware: String,
        /// Fleet root directory (board0/sd is created below it).
        #[arg(long)]
        root: String,
        /// Host HTTP port redirected to the board.
        #[arg(long)]
        http_port: u16,
        /// Host WebSocket port redirected to the board.
        #[arg(long)]
        ws_port: u16,
        /// Seconds to wait for the board.
        #[arg(long, default_value_t = 30)]
        wait: u64,
    },
    /// Boot a fleet of boards and report whether every one answers HTTP (local live fleet check).
    FleetCheck {
        /// Absolute path of the firmware binary.
        #[arg(long)]
        firmware: String,
        /// Fleet root directory (created with per-board SD folders).
        #[arg(long)]
        root: String,
        /// Number of boards.
        #[arg(long, default_value_t = 10)]
        boards: usize,
        /// First host port; board k uses base + 2k (HTTP) and base + 2k + 1 (WebSocket).
        #[arg(long)]
        port_base: u16,
        /// Seconds to wait for every board.
        #[arg(long, default_value_t = 60)]
        wait: u64,
    },
}

fn lock() -> Result<bench_types::firmware::FirmwareLock, String> {
    let text = std::fs::read_to_string("firmware.lock").map_err(|e| format!("firmware.lock: {e}"))?;
    bench_types::firmware::FirmwareLock::parse(&text)
}

fn git(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("git").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

fn firmware_command(command: &Command) -> Result<(), String> {
    let lock = lock()?;
    let pins = [
        ("third_party/SmoothieV2", &lock.smoothiev2),
        ("third_party/FreeRTOS-Kernel", &lock.freertos_kernel),
    ];
    match command {
        Command::FirmwareFetch => {
            for (dir, pin) in pins {
                if !std::path::Path::new(dir).exists() {
                    git(&["clone", "--no-checkout", &pin.url, dir])?;
                }
                git(&["-C", dir, "checkout", "--detach", &pin.commit])?;
                println!("{dir} at {}", pin.commit);
            }
        }
        Command::FirmwareVerify => {
            for (dir, pin) in pins {
                let head = git(&["-C", dir, "rev-parse", "HEAD"])?;
                if head != pin.commit {
                    return Err(format!("{dir} is at {head}, lock says {}", pin.commit));
                }
                if !git(&["-C", dir, "status", "--porcelain"])?.is_empty() {
                    return Err(format!("{dir} has local changes"));
                }
            }
            let record: Option<bench_types::firmware::BuildRecord> =
                std::fs::read_to_string("out/firmware/build.json")
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok());
            let problems = lockcheck::mismatches(&lock, std::path::Path::new("."), record.as_ref());
            if !problems.is_empty() {
                return Err(format!("firmware.lock does not match the repository:\n{}", problems.join("\n")));
            }
            let binary = std::fs::read("out/firmware/smoothie-bench-firmware")
                .map_err(|e| format!("no built firmware: {e}"))?;
            let digest = sha256_hex(&binary);
            if !lock.gate.binary_sha256.is_empty() && digest != lock.gate.binary_sha256 {
                return Err(format!("binary digest {digest} differs from the lock gate"));
            }
            println!("firmware verified: {digest}");
        }
        Command::FirmwareBuild { scratch } => {
            let status = std::process::Command::new("scripts/firmware-build.sh")
                .arg(scratch)
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!("firmware build failed: {status}"));
            }
        }
        Command::FirmwareDigests => {
            let (closure, recipe, copied) = lockcheck::input_digests(std::path::Path::new("."))?;
            println!(
                "closure_sha256 = \"{closure}\"\nrecipe_sha256 = \"{recipe}\"\ncopied_sha256 = \"{copied}\""
            );
        }
        Command::FirmwareInfo => {
            println!("smoothiev2 {} {}", lock.smoothiev2.url, lock.smoothiev2.commit);
            println!("freertos   {} {}", lock.freertos_kernel.url, lock.freertos_kernel.commit);
            match std::fs::read_to_string("out/firmware/build.json") {
                Ok(t) => println!("{t}"),
                Err(_) => println!("no build record"),
            }
        }
        Command::BoardSmoke { .. }
        | Command::FleetCheck { .. }
        | Command::RecordInspect { .. }
        | Command::RecordLog { .. }
        | Command::Replay { .. }
        | Command::Hash { .. }
        | Command::RecordCompress { .. }
        | Command::Convert { .. }
        | Command::ExportTypes { .. }
        | Command::Catalogue { .. }
        | Command::Package { .. }
        | Command::Sd { .. } => {}
        #[cfg(feature = "render-benchmark")]
        Command::BenchRender { .. } => {}
    }
    Ok(())
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let cli = Cli::parse();
    #[cfg(feature = "render-benchmark")]
    if let Command::BenchRender { renderer, backend, samples } = &cli.command {
        if let Err(message) = bench_cli::render_benchmark::run(renderer, backend, *samples) {
            println!("{}", serde_json::json!({"type":"error", "message":message}));
            std::process::exit(1);
        }
        return;
    }
    if let Command::Package { command } = cli.command {
        match package::run(command) {
            Ok(report) => println!("{report}"),
            Err(error) => {
                println!("{}", serde_json::json!({"type":"error","message":error.to_string()}));
                std::process::exit(1);
            }
        }
        return;
    }
    if let Command::Catalogue { command } = cli.command {
        std::process::exit(catalogue::run(command));
    }
    if let Command::Sd { command } = cli.command {
        if let Err(error) = sd::run(command) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(result) = record_command(&cli.command) {
        match result {
            Ok(code) => std::process::exit(code),
            Err((code, message)) => {
                eprintln!("{message}");
                std::process::exit(code);
            }
        }
    }
    if let Command::FleetCheck { firmware, root, boards, port_base, wait } = &cli.command {
        fleet_check(firmware, root, *boards, *port_base, *wait);
        return;
    }
    if !matches!(cli.command, Command::BoardSmoke { .. }) {
        if let Err(error) = firmware_command(&cli.command) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    if let Command::BoardSmoke { firmware, root, http_port, ws_port, wait } = cli.command {
        {
            match bench_boards::smoke::smoke_one_board(
                &firmware,
                &root,
                http_port,
                ws_port,
                Duration::from_secs(wait),
            ) {
                Ok(report) => println!("{report:?}"),
                Err(error) => {
                    eprintln!("smoke failed: {error}");
                    std::process::exit(1);
                }
            }
        }
    }
}

/// Runs the recording subcommands; `None` for any other command.
fn record_command(command: &Command) -> Option<Result<i32, (i32, String)>> {
    Some(match command {
        Command::RecordInspect { file, events, limit } => record::inspect(file, *events, *limit),
        Command::RecordLog { file, out } => record::log(file, out.as_deref()),
        Command::Replay { file, mode, speed, until_us, print } => {
            record::run_replay(file, mode, *speed, *until_us, print)
        }
        Command::Hash { file } => record::hash(file),
        Command::RecordCompress { file, out, level } => record::compress(file, out.as_deref(), *level),
        Command::Convert { input, output } => record::convert(input, output),
        Command::ExportTypes { out, check, emit } => {
            types_export::run(out.as_deref(), check.as_deref(), *emit)
        }
        _ => return None,
    })
}

/// Starts `boards` boards, waits for HTTP on all of them and prints one JSON line with the result.
fn fleet_check(firmware: &str, root: &str, boards: usize, port_base: u16, wait: u64) {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::Permissions::from_mode(0o700);
    let _ = std::fs::create_dir_all(root);
    let _ = std::fs::set_permissions(root, mode.clone());
    for k in 0..boards {
        let board = std::path::Path::new(root).join(format!("board{k}"));
        let sd = board.join("sd");
        let _ = std::fs::create_dir_all(&sd);
        let _ = std::fs::set_permissions(&board, mode.clone());
        let _ = std::fs::set_permissions(&sd, mode.clone());
        let _ = bench_config::first_boot::first_boot(&sd, bench_config::first_boot::Template::Minimal);
    }
    let started = std::time::Instant::now();
    match bench_boards::harness::FleetRunner::start(
        firmware,
        root,
        boards,
        port_base,
        3,
        Duration::from_mins(10),
    ) {
        Ok(mut fleet) => {
            let ready = fleet.wait_http_all(Duration::from_secs(wait));
            let report = fleet.describe();
            let clean = fleet.stop();
            println!(
                "{}",
                serde_json::json!({"type": "summary", "ready": ready, "seconds": started.elapsed().as_secs_f64(), "clean_stop": clean, "boards": report})
            );
            if !ready {
                std::process::exit(2);
            }
        }
        Err(error) => {
            println!("{}", serde_json::json!({"type": "error", "error": error}));
            std::process::exit(1);
        }
    }
}
