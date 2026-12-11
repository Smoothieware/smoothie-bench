//! Part of `snapshot`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// Commands of a machine session (spec 01 section 1.9.2; the M2 subset is supported, the rest answer
/// `command.unsupported`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ControlCommand {
    /// Withhold grants.
    Pause,
    /// Grant again.
    Resume,
    /// Back to the power-on state; boards re-declare.
    ResetSession {
        /// Keep the workpieces (M3 always keeps them: a session reset does not touch the stock).
        keep_workpieces: bool,
    },
    /// Playback speed, 0.1 to 100 (live sessions are capped at 1).
    SetPlaybackSpeed(f64),
    /// A hand tool change: the first tool mount now holds this tool-library entry, or nothing.
    LoadTool {
        /// Tool id from the library; `None` empties the mount.
        tool: Option<String>,
    },
    /// Load a new spool on an extruder.
    ReplaceSpool {
        /// Extruder peripheral id.
        extruder: String,
        /// Filament on the new spool, mm (`None`: the definition's spool length).
        length_mm: Option<f64>,
    },
    /// Forget the active warnings.
    ClearWarnings,
    /// Rebuild the machine from the current definition, keeping the workpiece.
    ReloadDefinition,
    /// Grant up to a simulated time, then hold (phase 02/12).
    StepTo {
        /// Target simulated time, µs.
        #[ts(type = "number")]
        sim_time_us: u64,
    },
    /// Replay only.
    Seek {
        /// Target simulated time, µs.
        #[ts(type = "number")]
        sim_time_us: u64,
    },
    /// Start recording the record stream to a new file.
    StartRecording {
        /// Absolute path of the `.sbrec` file to create.
        path: String,
        /// The file header (`sbrec::Meta`) as JSON.
        meta: String,
        /// The boards' card files (`sbrec::BoardContext` list) as JSON.
        boards: String,
    },
    /// Stop recording.
    StopRecording,
    /// Create (or replace: one workpiece per session in M3) the session's workpiece. The body is a
    /// `WorkpieceCreate` as JSON text (postcard cannot carry its tagged `shape`).
    CreateWorkpiece(String),
    /// Remove the workpiece.
    DeleteWorkpiece {
        /// Workpiece id.
        id: String,
    },
    /// Restore the initial stock (the epoch increments).
    ResetWorkpiece {
        /// Workpiece id.
        id: String,
    },
    /// Write an export of the workpiece to a file main then serves (`sbwp`, `stl` or `heightmap_png`).
    ExportWorkpiece {
        /// Workpiece id.
        id: String,
        /// Format name.
        format: String,
        /// Absolute output path (written atomically).
        path: String,
        /// Export at this cell level instead of the stored levels (`None`: as stored; plan 12 AR-16).
        #[serde(default)]
        level: Option<i8>,
    },
    /// A resolution command (`ResolutionCommand` as JSON text: view hints, policy, pins, level requests,
    /// resample, flow commands).
    Resolution(String),
    /// Applies a saved machine definition without replacing the stock.
    #[ts(skip)]
    ApplyDefinition {
        /// Library revision of the transported definition.
        machine_revision: u64,
        /// The validated library entry serialized as JSON for transport and crash recovery.
        definition_json: String,
    },
    /// Resets motion and restores the active workpiece's initial stock.
    #[ts(skip)]
    ResetSessionAndStock,
    /// Answers the `ask` board restart policy by keeping the workpiece.
    #[ts(skip)]
    KeepWorkpiece,
    /// Feed replay without waiting for wall time.
    #[ts(skip)]
    SetPlaybackUnpaced,
    /// Consume a number of replay events without resuming.
    #[ts(skip)]
    StepReplayEvents(u64),
    /// Consume replay events through a relative duration without resuming.
    #[ts(skip)]
    StepReplayTime(u64),
    /// Grant exactly this additional duration while live playback is paused.
    #[ts(skip)]
    StepLiveTime(u64),
    /// Force an electrical input level, or return the pin to the model.
    #[ts(skip)]
    SetInputOverride {
        /// Owning board.
        board: crate::BoardId,
        /// Physical pin.
        pin: crate::PinIndex,
        /// Forced level, or model ownership on release.
        level: Option<bool>,
    },
    /// Clears retained sensor results.
    #[ts(skip)]
    ClearProbeResults,
    /// Select the grant policy for subsequent live probe cycles.
    #[ts(skip)]
    SetProbePacing(crate::api::ProbePacing),
    /// Release electrical ownership of a pin to its firmware.
    #[ts(skip)]
    SetInputFirmwareIdle {
        /// Owning board.
        board: crate::BoardId,
        /// Physical pin.
        pin: crate::PinIndex,
    },
    /// Rename or move the workpiece (paused, or before its first motion).
    UpdateWorkpiece {
        /// Workpiece id.
        id: String,
        /// A `WorkpiecePatch` as JSON text (postcard cannot skip its absent fields).
        patch: String,
    },
    /// Take the connected body of material around a point out of the workpiece (a cut-out piece).
    RemoveBody {
        /// Workpiece id.
        id: String,
        /// A point inside the body, in the workpiece frame, mm.
        seed_mm: [f64; 3],
    },
    /// Put a marker into the active recording.
    MarkRecording {
        /// Text.
        label: String,
    },
}

impl ControlCommand {
    /// The `snake_case` name used in logs and errors.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::ResetSession { .. } | Self::ResetSessionAndStock => "reset_session",
            Self::KeepWorkpiece => "keep_workpiece",
            Self::SetPlaybackSpeed(_) | Self::SetPlaybackUnpaced => "set_playback_speed",
            Self::ReplaceSpool { .. } => "replace_spool",
            Self::LoadTool { .. } => "load_tool",
            Self::ClearWarnings => "clear_warnings",
            Self::ReloadDefinition | Self::ApplyDefinition { .. } => "reload_definition",
            Self::StepTo { .. } | Self::StepLiveTime(_) => "step_to",
            Self::StepReplayEvents(_) | Self::StepReplayTime(_) => "step_replay",
            Self::Seek { .. } => "seek",
            Self::StartRecording { .. } => "start_recording",
            Self::StopRecording => "stop_recording",
            Self::CreateWorkpiece(_) => "create_workpiece",
            Self::DeleteWorkpiece { .. } => "delete_workpiece",
            Self::ResetWorkpiece { .. } => "reset_workpiece",
            Self::UpdateWorkpiece { .. } => "update_workpiece",
            Self::ExportWorkpiece { .. } => "export_workpiece",
            Self::Resolution(_) => "resolution",
            Self::SetInputOverride { .. } => "set_input_override",
            Self::ClearProbeResults => "clear_probe_results",
            Self::SetProbePacing(_) => "set_probe_pacing",
            Self::SetInputFirmwareIdle { .. } => "set_input_firmware_idle",
            Self::RemoveBody { .. } => "remove_body",
            Self::MarkRecording { .. } => "mark_recording",
        }
    }
}

/// Why a command was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CommandError {
    /// `command.unsupported`, `command.invalid_argument`, `command.state_conflict`, `command.no_definition`.
    pub code: String,
    /// Human-readable explanation.
    pub message: String,
}

impl CommandError {
    /// A command error.
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}
