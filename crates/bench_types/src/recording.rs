//! Recording routes (spec 06 section 6.17).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One row of `GET /recordings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecordingSummary {
    /// Id (the file name without `.sbrec`).
    pub id: String,
    /// Shown name (the id).
    pub name: String,
    /// `YYYY-MM-DD HH:mm:ss` (UTC).
    pub created_at: String,
    /// Longest simulated time span of a board.
    #[ts(type = "number")]
    pub duration_us: u64,
    /// Firmware records.
    #[ts(type = "number")]
    pub records: u64,
    /// File size.
    #[ts(type = "number")]
    pub bytes: u64,
    /// Machine recorded.
    pub machine_id: String,
    /// Definition revision at the start.
    #[ts(type = "number | null")]
    pub machine_revision: Option<u64>,
    /// Boards recorded.
    pub board_ids: Vec<String>,
    /// The file ends inside an entry or has no footer.
    pub is_truncated: bool,
    /// Entries were dropped while recording.
    pub is_lossy: bool,
}

/// An operator marker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecordingMarker {
    /// Text.
    pub label: String,
    /// Time since the recording started, µs.
    #[ts(type = "number")]
    pub wall_offset_us: u64,
    /// Simulated time it was set, µs: where a replay starts from it (`null` in older recordings).
    #[ts(type = "number | null")]
    pub sim_time_us: Option<u64>,
}

/// `GET /recordings/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecordingDetails {
    /// The list row.
    pub summary: RecordingSummary,
    /// Version that recorded it.
    pub bench_version: String,
    /// Free text of the header.
    pub note: String,
    /// The machine definition at the start.
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
    /// Generation starts: board id, generation and the card files.
    #[ts(type = "Array<Record<string, unknown>>")]
    pub generations: Vec<serde_json::Value>,
    /// Markers.
    pub markers: Vec<RecordingMarker>,
}

/// `POST /sessions/{id}/recording`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RecordingRequestBody {
    /// `start`, `stop` or `marker`.
    pub action: RecordingAction,
    /// Recording id; derived from the time and machine when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// With `marker`: its text (1 to 200 characters).
    #[serde(default)]
    #[ts(optional)]
    pub label: Option<String>,
}

/// What to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum RecordingAction {
    /// Start recording.
    Start,
    /// Stop and close the file.
    Stop,
    /// Put a named marker at the present moment of the active recording.
    Marker,
}

/// `GET /sessions/{id}/recording`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionRecording {
    /// Whether the session records now.
    pub is_active: bool,
    /// The active recording.
    pub status: Option<crate::snapshot::RecordingStatus>,
}
