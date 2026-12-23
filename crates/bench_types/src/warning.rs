//! Warnings and the registry of warning codes.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How serious a warning is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum WarningSeverity {
    /// Informational.
    Info,
    /// Needs attention.
    Caution,
    /// Something does not work.
    Problem,
}

/// A warning with a stable code (see `ALL_WARNING_CODES`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Warning {
    /// Stable machine-readable code such as `board.port_in_use`.
    pub code: String,
    /// Severity.
    pub severity: WarningSeverity,
    /// What it is about (a board id, a pin), if anything.
    pub subject: Option<String>,
    /// Human-readable explanation.
    pub message: String,
}

/// One warning occurrence in a machine session. An active warning may update its message while keeping its id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionWarning {
    /// Opaque occurrence id, also used as the timeline marker reference.
    pub warning_id: String,
    /// First observed simulated time in µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// Stable machine-readable code.
    pub code: String,
    /// Severity.
    pub severity: WarningSeverity,
    /// What it is about (a board id, a pin), if anything.
    pub subject: Option<String>,
    /// Human-readable explanation.
    pub message: String,
    /// Evidence supplied by the warning's producer.
    pub context: WarningContext,
    /// The warning says that the feature is unsupported by this bench.
    pub is_unsupported_notice: bool,
}

impl SessionWarning {
    /// Assigns occurrence data to a warning as it enters the session.
    #[must_use]
    pub fn first_seen(
        warning: Warning,
        warning_id: String,
        sim_time_us: u64,
        context: WarningContext,
    ) -> Self {
        let Warning { code, severity, subject, message } = warning;
        let is_unsupported_notice = matches!(
            code.as_str(),
            INGEST_FORMAT_UNSUPPORTED
                | BOARD_UNSUPPORTED_MODULE
                | BOARD_UNSUPPORTED_ADC3
                | BOARD_UNSUPPORTED_UART
                | BOARD_UNSUPPORTED_USB
                | FASTBOARD_UNSUPPORTED_COMMAND
                | MAKERA_FAST_UNSUPPORTED
        );
        Self { warning_id, sim_time_us, code, severity, subject, message, context, is_unsupported_notice }
    }
}

/// Machine coordinates and identifiers known at the time a warning was raised.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WarningContext {
    /// Owning board, when the warning belongs to one.
    pub board_id: Option<String>,
    /// Affected axis, when known.
    pub axis_id: Option<String>,
    /// Tool involved in the occurrence.
    pub tool_id: Option<String>,
    /// Position in the machine frame, in mm.
    pub position_mm: Option<[f64; 3]>,
    /// Where and with what a collision happened (collision codes only).
    // No `skip_serializing_if`: checkpoints store warnings with postcard, which needs every field.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub collision: Option<Box<CollisionEvidence>>,
}

/// How a collision position was obtained (plan improve-6 section 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum CollisionLocation {
    /// A witness point the producing process verified on both bodies.
    Contact,
    /// The detection was a yes or no test: the point is the tool tip when it was detected, not the contact.
    ToolTipAtDetection,
}

/// The evidence a process attaches where it establishes a collision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CollisionEvidence {
    /// The body that was hit: `material` for the stock, `the table`, or a fixture id.
    pub body: String,
    /// The tool involved.
    pub tool_id: String,
    /// The part of the tool involved: `shank`, `holder` or `tool`.
    pub tool_part: String,
    /// Motion segment during which it was detected (decimal, it can exceed 2^53).
    pub segment_id: String,
    /// The point in the part frame (stock coordinates plus stock origin), in mm; `None` when its frame is
    /// unknown, so only the text and time are kept.
    pub part_position_mm: Option<[f64; 3]>,
    /// What the point means.
    pub location: CollisionLocation,
}

/// One page of retained session warning occurrences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WarningJournal {
    /// Simulator process generation. A different generation has a new cursor.
    pub generation: u32,
    /// Number of requested occurrences evicted before the first retained item.
    #[ts(type = "number")]
    pub dropped: u64,
    /// Exclusive cursor after the returned items.
    #[ts(type = "number")]
    pub next_index: u64,
    /// Exclusive cursor after the newest recorded occurrence.
    #[ts(type = "number")]
    pub end_index: u64,
    /// Occurrences in recording order.
    pub items: Vec<SessionWarning>,
}

/// Adaptive-resolution and flow codes of spec 12, named like process warnings (`RES_*`, `FLOW_*`).
pub const RES_FULL_TOO_BIG: &str = "RES_FULL_TOO_BIG";
/// The cells the tool and the pins need do not fit the memory budget.
pub const RES_BUDGET_EXCEEDED: &str = "RES_BUDGET_EXCEEDED";
/// The op log dropped its oldest ops; cells older than that cannot be refined exactly.
pub const RES_LOG_TRUNCATED: &str = "RES_LOG_TRUNCATED";
/// More than ten holds in a minute.
pub const FLOW_HELD_REPEATED: &str = "FLOW_HELD_REPEATED";
/// The firmware's record ring overflowed; the grant window was halved.
pub const FLOW_RING_DROPPED: &str = "FLOW_RING_DROPPED";

/// The spec 12 codes with their default severity.
pub const RESOLUTION_WARNING_CODES: &[(&str, WarningSeverity)] = &[
    (RES_FULL_TOO_BIG, WarningSeverity::Caution),
    (RES_BUDGET_EXCEEDED, WarningSeverity::Caution),
    (RES_LOG_TRUNCATED, WarningSeverity::Caution),
    (FLOW_HELD_REPEATED, WarningSeverity::Caution),
    (FLOW_RING_DROPPED, WarningSeverity::Problem),
];

/// The default severity of a known code (`family.name` codes and the spec 12 codes), `None` when unknown.
#[must_use]
pub fn default_severity(code: &str) -> Option<WarningSeverity> {
    ALL_WARNING_CODES.iter().chain(RESOLUTION_WARNING_CODES).find(|(c, _)| *c == code).map(|(_, s)| *s)
}

macro_rules! warning_codes {
    ($( $ident:ident = $code:literal, $severity:ident; )*) => {
        $( #[doc = $code] pub const $ident: &str = $code; )*
        /// Every known code with its default severity.
        pub const ALL_WARNING_CODES: &[(&str, WarningSeverity)] = &[ $( ($code, WarningSeverity::$severity) ),* ];
    };
}
warning_codes! {
    INGEST_DROPPED = "ingest.dropped", Problem;
    INGEST_OVERFLOW = "ingest.overflow", Problem;
    INGEST_BAD_PACKET = "ingest.bad_packet", Caution;
    INGEST_FORMAT_UNSUPPORTED = "ingest.format_unsupported", Problem;
    INGEST_UNKNOWN_KIND = "ingest.unknown_kind", Info;
    INGEST_UNDECLARED_INDEX = "ingest.undeclared_index", Caution;
    INGEST_BAD_DECLARATION = "ingest.bad_declaration", Caution;
    INGEST_BAD_RECORD = "ingest.bad_record", Caution;
    INGEST_FORMAT_MISMATCH = "ingest.format_mismatch", Caution;
    INGEST_GENERATION_MISMATCH = "ingest.generation_mismatch", Problem;
    INGEST_NO_RESTART_MARKER = "ingest.no_restart_marker", Caution;
    INGEST_TIME_CLAMPED = "ingest.time_clamped", Info;
    INGEST_UNEXPECTED_KIND = "ingest.unexpected_kind", Info;
    INGEST_MALFORMED_PACKET = "ingest.malformed_packet", Caution;
    INGEST_BOARD_SILENT = "ingest.board_silent", Caution;
    STREAM_STATE_DIVERGENCE = "stream.state_divergence", Caution;
    RECORDING_LOSSY = "recording.lossy", Caution;
    SESSION_TIME_WENT_BACKWARDS = "session.time_went_backwards", Caution;
    SESSION_BOARD_RESTARTED = "session.board_restarted", Info;
    SESSION_CONFIG_INCOMPATIBLE = "session.config_incompatible", Problem;
    SESSION_SNAPSHOT_DIVERGENCE = "session.snapshot_divergence", Caution;
    BOARD_FIRMWARE_UNPINNED = "board.firmware_unpinned", Problem;
    BOARD_PORT_IN_USE = "board.port_in_use", Problem;
    BOARD_EXPOSED_BIND = "board.exposed_bind", Caution;
    BOARD_CRASH_LOOP = "board.crash_loop", Problem;
    BOARD_SIMULATOR_CRASH_LOOP = "board.simulator_crash_loop", Problem;
    BOARD_SD_WRITEBACK_FAILED = "board.sd_writeback_failed", Caution;
    BOARD_SANDBOX_UNAVAILABLE = "board.sandbox_unavailable", Caution;
    BOARD_UNSUPPORTED_MODULE = "board.unsupported_module", Problem;
    BOARD_UNSUPPORTED_ADC3 = "board.unsupported_adc3", Info;
    BOARD_UNSUPPORTED_UART = "board.unsupported_uart", Caution;
    BOARD_UNSUPPORTED_USB = "board.unsupported_usb", Info;
    BOARD_FIRMWARE_ERROR = "board.firmware_error", Caution;
    BOARD_RESTART_REQUIRED = "board.restart_required", Info;
    MAKERA_FAST_UNSUPPORTED = "makera.fast_unsupported", Caution;
    FASTBOARD_UNSUPPORTED_COMMAND = "fastboard.unsupported_command", Caution;
    SERVER_RENDER_UNAVAILABLE = "server.render_unavailable", Info;
    RENDER_DEVICE_LOST = "render.device_lost", Caution;
    SERVER_RECORDER_LOSSY = "server.recorder_lossy", Caution;
    SERVER_SIMULATION_SATURATED = "server.simulation_saturated", Caution;
    MACHINE_OUT_OF_TRAVEL = "machine.out_of_travel", Caution;
    MACHINE_UNHOMED_MOTION = "machine.unhomed_motion", Caution;
    MACHINE_KINEMATICS_MISMATCH = "machine.kinematics_mismatch", Problem;
    MACHINE_KINEMATICS_INVALID = "machine.kinematics_invalid", Problem;
    MACHINE_STEPS_PER_UNIT_MISMATCH = "machine.steps_per_unit_mismatch", Caution;
    MACHINE_MESH_MISSING = "machine.mesh_missing", Info;
    MACHINE_HOMING_DETECTED = "machine.homing_detected", Info;
    INPUT_USER_OVERRIDE = "INPUT_USER_OVERRIDE", Caution;
    PROBE_LATE_EDGE = "PROBE_LATE_EDGE", Caution;
    PROBE_CRASH = "PROBE_CRASH", Problem;
    PROBE_ARMED_WHILE_CUTTING = "PROBE_ARMED_WHILE_CUTTING", Caution;
    INPUT_OVERRIDE_UNREAD = "INPUT_OVERRIDE_UNREAD", Info;
    RETURN_CHANNEL_UNAVAILABLE = "RETURN_CHANNEL_UNAVAILABLE", Caution;
    PROBE_FALSE_TRIGGER = "PROBE_FALSE_TRIGGER", Caution;
    PROBE_NO_CONTACT = "PROBE_NO_CONTACT", Caution;
    PROBE_MESH_UNAVAILABLE = "PROBE_MESH_UNAVAILABLE", Caution;
    UNSUPPORTED_FEATURE = "UNSUPPORTED_FEATURE", Caution;
    WKS_PART_NOT_HELD = "WKS_PART_NOT_HELD", Caution;
}
