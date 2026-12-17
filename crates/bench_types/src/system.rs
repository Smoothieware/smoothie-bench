//! Version and server settings (spec 06 sections 6.4 and 6.19).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// How the server was built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BuildInfo {
    /// Source commit, when the build knew it.
    pub commit: Option<String>,
    /// `release` or `debug`.
    pub profile: String,
}

/// The firmware the server was pinned to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct VersionFirmware {
    /// Pinned `SmoothieV2` commit.
    pub revision: String,
    /// The executable in use was built from the pinned inputs.
    pub matches_lock: bool,
}

/// The graphics device used for rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct GpuInfo {
    /// The server renders with a graphics device.
    pub available: bool,
    /// Adapter name.
    pub adapter: Option<String>,
    /// Graphics interface.
    pub backend: Option<String>,
    /// The adapter is a processor implementation.
    pub software_fallback: bool,
}

/// `GET /version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct VersionInfo {
    /// `smoothie-bench`.
    pub product: String,
    /// Server version.
    pub server_version: String,
    /// API version.
    pub api_version: u32,
    /// Build.
    pub build: BuildInfo,
    /// Firmware.
    pub firmware: VersionFirmware,
    /// What this server can do; the UI hides the rest.
    pub features: Vec<String>,
    /// Graphics.
    pub gpu: GpuInfo,
    /// The API listens beyond this computer.
    pub is_api_lan_exposed: bool,
}

/// Effective settings used by new live sessions.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionDefaults {
    /// Hold simulated time on a blocking compatibility finding.
    pub strict_compatibility: bool,
    /// What a board restart does to the workpiece: `keep_workpiece`, `reset_workpiece` or `ask`.
    pub on_board_restart: String,
}

/// Effective pace defaults of live sessions (spec 06 section 6.19).
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PaceDefaults {
    /// Nominal grant window, µs.
    #[ts(type = "number")]
    pub window_us: u64,
    /// Probe lockstep window, µs.
    #[ts(type = "number")]
    pub probe_window_us: u64,
    /// Whether a load hold resumes by itself.
    pub is_auto_resume: bool,
    /// Simulation lag that starts throttling, µs.
    #[ts(type = "number")]
    pub lag_engage_us: u64,
    /// Simulation lag that ends throttling, µs.
    #[ts(type = "number")]
    pub lag_release_us: u64,
}

/// Effective resolution defaults of live sessions (spec 06 section 6.19).
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ResolutionDefaults {
    /// `optimized` or `full`.
    pub default_mode: String,
    /// Display quality: screen pixels per ray spacing.
    pub target_pixels_per_cell: f64,
    /// Memory budget, MB (0 = unlimited).
    pub memory_budget_mb: u32,
    /// Probe window pitch, mm.
    pub probe_pitch_mm: f64,
}

/// Effective defaults of new workpieces.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceDefaults {
    /// Pitch of a workpiece created without one, mm (0.01 to 1.0).
    pub default_pitch_mm: f64,
}

/// Effective recorder settings.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecorderDefaults {
    /// Start recording each new live session automatically.
    pub auto_start: bool,
}

/// Server API settings that require a restart.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ApiDefaults {
    /// Listen address of the API and UI.
    pub bind: String,
    /// Listen port of the API and UI.
    pub port: u16,
    /// Enables the HTTP shutdown endpoint.
    pub allow_shutdown_endpoint: bool,
    /// Serves the built UI at `/`.
    pub serve_ui: bool,
    /// Folder of the built UI; empty means the one next to the server.
    pub ui_dir: String,
}

/// Folder settings, read at startup.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PathsDefaults {
    /// Data directory; empty means the default folder.
    pub data_dir: String,
}

/// Board settings, read at startup.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardsDefaults {
    /// Host HTTP port of the first board; its WebSocket port is the next one.
    pub port_base: u16,
    /// Firmware executable; empty means the one next to the server.
    pub firmware: String,
    /// Accept a firmware that does not match the pinned build record.
    pub allow_unpinned_firmware: bool,
    /// Starts the boards marked to start with the server.
    pub autostart: bool,
    /// `exact` (the real firmware, step by step) or `fast` (the bench executes G-code itself, plan 31).
    /// Changing it restarts the running boards in the new mode.
    pub emulation: String,
    /// Fast board executable; empty means the one next to the server.
    pub fastboard: String,
}

/// Renderer settings, read at startup.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RenderDefaults {
    /// `auto`, `gpu`, `software` or `off`.
    pub backend: String,
    /// Number of renderer processes, 1 to 8.
    pub processes: u8,
}

/// Time allowed for each child to exit before being killed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ShutdownDeadlines {
    /// Firmware deadline in milliseconds.
    pub board_ms: u32,
    /// Simulator deadline in milliseconds.
    pub simulator_ms: u32,
}

/// Effective `GET /settings` response and successful patch readback.
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ServerSettingsView {
    /// Server API settings.
    pub api: ApiDefaults,
    /// Folders.
    pub paths: PathsDefaults,
    /// Board startup settings.
    pub boards: BoardsDefaults,
    /// Renderer startup settings.
    pub render: RenderDefaults,
    /// Child shutdown deadlines.
    pub shutdown: ShutdownDeadlines,
    /// Session defaults.
    pub session: SessionDefaults,
    /// Recording defaults.
    pub recorder: RecorderDefaults,
    /// Pace defaults.
    pub pace: PaceDefaults,
    /// Resolution defaults.
    pub resolution: ResolutionDefaults,
    /// Workpiece defaults.
    pub workpiece: WorkpieceDefaults,
    /// Origin of each dotted key: `default`, `file` or `env`.
    pub sources: BTreeMap<String, String>,
}
