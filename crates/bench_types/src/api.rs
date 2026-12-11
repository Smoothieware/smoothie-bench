//! HTTP and WebSocket contracts of the M2 API slice (spec 06; plan 03 step 3.12). JSON only: these types never
//! cross the postcard control socket, so they use internally tagged enums as spec 06 section 6.2 asks.
use crate::snapshot::SessionState;
pub use crate::ws_api::{close_code, ClientMessage, ServerMessage, Topic};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
mod part;
pub use part::{
    BoardFileView, DuplicateRequest, FileDiagnostic, FromTemplateRequest, PinCatalog, PinCatalogEntry,
    PinUseView, SaveAsTemplateRequest, TemplateSummary,
};

/// API version carried in `X-Bench-Api-Version` and the WebSocket `hello`.
pub const API_VERSION: u32 = 1;

/// Authority for the electrical level in a bench-driven pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum InputSource {
    /// The machine model.
    Model,
    /// A user-forced level.
    User,
    /// The firmware's configured electrical idle state.
    Firmware,
}

/// The state of a bench-driven firmware input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DrivenInput {
    /// Owning board.
    pub board_id: String,
    /// Physical pin name, for example PB10.
    pub pin: String,
    /// Input role from the machine definition.
    pub role: String,
    /// Forced electrical level (0 or 1), absent when the firmware owns the pin.
    pub level: Option<u8>,
    /// Which owner sets the level.
    pub source: InputSource,
    /// Simulated microsecond of the last level or source change.
    #[ts(type = "number")]
    pub since_sim_time_us: u64,
}

/// The session's bench-driven inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DrivenInputs {
    /// Inputs, one row per role and physical pin.
    pub items: Vec<DrivenInput>,
}

/// Force an electrical level on a bench-driven pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ForceInputRequest {
    /// Electrical level (0 or 1).
    pub level: u8,
}

/// Sensor source of a measured transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum ProbeSource {
    /// A virtual probe tip.
    Probe,
    /// A virtual endstop.
    Endstop,
    /// A virtual tool setter.
    ToolSetter,
}

/// Grant policy for an armed probe in a live session.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum ProbePacing {
    /// Confirm near-contact steps at short, held grant ceilings.
    #[default]
    Lockstep,
    /// Keep normal pacing and deliver the edge when contact is found.
    Lookahead,
}

/// Firmware timing information for a simulated probe transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProbeTiming {
    /// Session pacing policy when this edge was sent.
    pub pacing_mode: ProbePacing,
    /// Earliest projected application time, in simulated microseconds.
    #[ts(type = "number")]
    pub applied_from_us: u64,
    /// Latest projected application time, in simulated microseconds.
    #[ts(type = "number")]
    pub applied_until_us: u64,
    /// Grant ceiling minus the conditioned edge time, in microseconds.
    #[ts(type = "number")]
    pub lateness_us: u64,
    /// Maximum travel over the lateness at the armed probe's requested feed, if known.
    pub error_mm: Option<f64>,
    /// Travel budget for the active grant window or the observed lateness if larger, if the feed is known.
    pub error_budget_mm: Option<f64>,
    /// When the firmware actually installed this override, if observed.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub applied_at_us: Option<u64>,
    /// When the firmware first read this override, if observed before it changed.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub first_read_at_us: Option<u64>,
}

/// One measured sensor transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProbeResult {
    /// Monotonic sequence within the session.
    #[ts(type = "number")]
    pub index: u64,
    /// Conditioned switch time in simulated microseconds, before any firmware read.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Position in the machine's part frame.
    pub position_mm: [f64; 3],
    /// Where the probe's reference point was when the switch changed, in the part frame.
    pub sensor_position_mm: Option<[f64; 3]>,
    /// True for contact and false for release.
    pub is_contact: bool,
    /// Which kind of sensor changed.
    pub source: ProbeSource,
    /// Sensor id in the machine definition.
    pub probe_id: String,
    /// Reference surface from the measurement request, if provided.
    pub expected_surface_mm: Option<f64>,
    /// Difference from the expected surface, if available.
    pub deviation_mm: Option<f64>,
    /// Workpiece hit by the probe, if present.
    pub body_id: Option<String>,
    /// Outward surface normal in the part frame when the contact has a well-defined normal.
    #[serde(default)]
    pub normal: Option<[f64; 3]>,
    /// Optional outward normal estimated from neighboring precision display rays.
    #[serde(default)]
    pub display_normal: Option<[f64; 3]>,
    /// Stock material name, when the contact hit material in the workpiece.
    #[serde(default)]
    pub material: Option<String>,
    /// Largest of contact tolerance, local motor-step displacement and pacing travel limit, in µm.
    #[serde(default)]
    pub effective_resolution_um: Option<f64>,
    /// Geometric solver tolerance used for this contact, in µm.
    #[serde(default)]
    pub contact_tolerance_um: Option<f64>,
    /// The measured tool length for a calibrated fixed setter contact.
    #[serde(default)]
    pub tool_length: Option<ToolSetterResult>,
    /// Live board timing. Unavailable without a live electrical destination and a grant in force.
    #[serde(default)]
    pub timing: Option<ProbeTiming>,
}

/// A fixed setter measurement of the mounted tool's stick-out from its gauge plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolSetterResult {
    /// Tool library identifier of the measured tool.
    pub tool_id: String,
    /// Distance along the tool axis from the gauge plane to the contact.
    pub length_mm: f64,
}

/// Retained sensor transitions in ascending index order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProbeResults {
    /// Current session pacing policy.
    #[serde(default)]
    pub pacing_mode: ProbePacing,
    /// Rows at or after the requested index.
    pub items: Vec<ProbeResult>,
}

/// Least-squares plane and extremes over the probe contacts, for bed levelling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProbeGridSummary {
    /// Contacts used.
    pub count: u32,
    /// Lowest contact height.
    pub min_z_mm: f64,
    /// Highest contact height.
    pub max_z_mm: f64,
    /// Plane rise per millimetre of X.
    pub slope_x: f64,
    /// Plane rise per millimetre of Y.
    pub slope_y: f64,
    /// Plane height at X0 Y0.
    pub z_at_origin_mm: f64,
    /// Peak-to-valley vertical distance of the contacts from the plane.
    pub flatness_mm: f64,
}

/// The latest contact and the most recent earlier contact on an opposing face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct EdgeFindSummary {
    /// Earlier result index.
    #[ts(type = "number")]
    pub first_index: u64,
    /// Later result index.
    #[ts(type = "number")]
    pub second_index: u64,
    /// Distance between the two trigger positions along the face normal; it includes the tip size.
    pub separation_mm: f64,
    /// Midpoint of the two trigger positions; the tip size cancels along the normal.
    pub centre_mm: [f64; 3],
}

/// `GET /sessions/{id}/probe_results/summary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProbeSummary {
    /// Absent with fewer than three contacts or when they lie on one line.
    pub grid: Option<ProbeGridSummary>,
    /// Absent without two contacts on opposing faces.
    pub edge: Option<EdgeFindSummary>,
}

/// Overall health (spec 06 section 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// Every component healthy.
    Ok,
    /// A component is restarting, crashed or failed (HTTP 200).
    Degraded,
    /// A running session stopped publishing snapshots (HTTP 503).
    Stalled,
}

/// One component of the health report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct HealthComponent {
    /// `simulator`, `renderer` or `board`.
    pub kind: String,
    /// Component id.
    pub id: String,
    /// Component state (`running`, `waiting_for_board`, `no_snapshot`, ...).
    pub state: String,
    /// Detail text.
    pub detail: Option<String>,
}

/// `GET /api/v1/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct HealthResponse {
    /// Overall status.
    pub status: HealthStatus,
    /// Components.
    pub components: Vec<HealthComponent>,
    /// Server version (plan 03 step 3.12).
    pub version: String,
    /// Seconds since the server started (plan 03 step 3.12).
    #[ts(type = "number")]
    pub uptime_s: u64,
}

/// Body of every non-2xx JSON response (spec 06 section 6.20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ApiErrorBody {
    /// Stable lower-case code.
    pub code: String,
    /// Human-readable message.
    pub message: String,
    /// Structured details (`null` when none).
    #[ts(type = "unknown")]
    pub details: serde_json::Value,
    /// Request id, as in `X-Request-Id`.
    pub request_id: String,
    /// Link to the error documentation.
    pub docs: String,
}

/// Every list endpoint (spec 06 section 6.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ListPage<T> {
    /// Items.
    pub items: Vec<T>,
    /// Cursor of the next page.
    pub next_cursor: Option<String>,
}

/// The simulator of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SimulatorView {
    /// `sim_<machine_id>`.
    pub process_id: String,
    /// Process id when running.
    pub pid: Option<u32>,
    /// `running`, `unavailable`, `stopped`.
    pub state: String,
}

/// Links of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionLinks {
    /// State endpoint.
    pub state: String,
    /// Playback endpoint.
    pub playback: String,
    /// WebSocket endpoint.
    pub ws: String,
}

/// `GET /api/v1/sessions/{id}` (spec 06 section 6.8.1, M2 subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionView {
    /// Library revision actually loaded by the simulator.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub machine_revision: Option<u64>,
    /// Session id (the machine id for live sessions).
    pub id: String,
    /// `live` (replay sessions arrive with phase 02 wiring).
    pub kind: String,
    /// State from the latest snapshot (`starting` before the first one).
    pub state: SessionState,
    /// Machine id.
    pub machine_id: String,
    /// Boards of the machine.
    pub board_ids: Vec<String>,
    /// Simulator process.
    pub simulator: SimulatorView,
    /// Id of the latest snapshot.
    #[ts(type = "number | null")]
    pub snapshot_id: Option<u64>,
    /// Links.
    pub links: SessionLinks,
}

/// The observed process while a toolpath sample was recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ToolPathState {
    /// Travel without an active process.
    Rapid,
    /// Motion with a commanded spindle.
    Cutting,
    /// Motion feeding filament.
    Extruding,
    /// Motion with active laser power.
    LaserOn,
    /// Motion with an active probe cycle.
    Probing,
    /// Dwell or another process.
    Other,
}

/// One tool tip sample in machine coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolPathPoint {
    /// Simulated time, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Machine-frame tool tip, mm.
    pub position_mm: [f64; 3],
    /// Process state.
    pub state: ToolPathState,
}

/// `GET /api/v1/sessions/{id}/state/path`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolPath {
    /// Chronologically ordered, decimated toolpath samples.
    pub points: Vec<ToolPathPoint>,
}

/// The string accepted by the speed field to select unpaced replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum UnpacedSpeed {
    /// Feed the next available batch immediately.
    Max,
}

/// Playback speed as it appears in JSON.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(untagged)]
pub enum PlaybackSpeed {
    /// Simulated seconds per wall second.
    Multiple(f64),
    /// As fast as the replay can be processed.
    Unpaced(UnpacedSpeed),
}

/// `GET /api/v1/sessions/{id}/playback` (spec 06 section 6.10.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Flat wire contract: each flag is an independent API field.
pub struct PlaybackState {
    /// `live` or `replay`.
    pub mode: String,
    /// True while paused.
    pub is_paused: bool,
    /// Playback speed.
    pub speed: PlaybackSpeed,
    /// True when a requested speed above 1 was stored as 1 (live).
    pub speed_capped: bool,
    /// Latest simulated time, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Current live time or the end of the loaded recording, µs.
    #[ts(type = "number")]
    pub max_sim_time_us: u64,
    /// Whether the session currently accepts a step.
    pub can_step: bool,
    /// Whether the session currently supports seeking.
    pub can_seek: bool,
    /// Measured simulation progress per wall second over the last two seconds.
    pub wall_to_sim_ratio: f64,
}

/// One paused step, measured in elapsed simulated time or decoded replay events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(untagged)]
#[serde(deny_unknown_fields)]
pub enum PlaybackStep {
    /// Feed through the elapsed time relative to the current position.
    Time {
        /// Step duration, µs.
        #[ts(type = "number")]
        sim_time_us: u64,
    },
    /// Feed a number of decoded events.
    Events {
        /// Number of events.
        #[ts(type = "number")]
        events: u64,
    },
}

/// `POST /api/v1/sessions/{id}/playback` body (any subset).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PlaybackRequest {
    /// Pause or resume.
    #[serde(default)]
    pub is_paused: Option<bool>,
    /// New speed.
    #[serde(default)]
    pub speed: Option<PlaybackSpeed>,
    /// A step while paused.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub step: Option<PlaybackStep>,
    /// Move a replay to an absolute simulated time, µs.
    #[serde(default)]
    #[ts(optional = nullable, type = "number | null")]
    pub seek_sim_time_us: Option<u64>,
}

/// `POST /api/v1/sessions/{id}/reset` body (optional).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ResetRequest {
    /// Keep the workpieces.
    #[serde(default)]
    pub keep_workpieces: bool,
}

/// `POST /api/v1/sessions/{id}/extruders/{extruder}/spool` body (optional).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SpoolRequest {
    /// Filament on the new spool, mm (absent: the definition's spool length).
    #[serde(default)]
    pub length_mm: Option<f64>,
}

/// Answer of a command endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CommandAccepted {
    /// Session id.
    pub session_id: String,
    /// Command name.
    pub command: String,
}

/// `GET /api/v1/machines` item (spec 06 section 6.12, M2 subset).
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineSummary {
    /// Machine id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Kinematics family (`cartesian`, `corexy`, ...).
    pub kinematics: String,
    /// Boards whose `board.toml` names this machine.
    pub board_ids: Vec<String>,
    /// Process families (`milling`, `fdm`, ...).
    pub family_tags: Vec<String>,
    /// Number of axes.
    pub axis_count: u32,
    /// Bumped on each successful write.
    #[ts(type = "number")]
    pub revision: u64,
    /// Last write, RFC 3339 UTC.
    pub updated_at: String,
    /// Template the definition was created from.
    pub template_of: Option<String>,
    /// Load error, when the file does not parse (the item is still listed).
    pub error: Option<String>,
}
