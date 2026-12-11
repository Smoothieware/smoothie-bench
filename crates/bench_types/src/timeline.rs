//! Playback density and timeline markers (spec 06 section 6.10.2).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Counts in one timeline bin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DensityBin {
    /// Individual actuator steps.
    #[ts(type = "number")]
    pub steps: u64,
    /// Total decoded records, including steps.
    #[ts(type = "number")]
    pub records: u64,
}

/// Kind of event shown on the playback timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum MarkerKind {
    /// The simulator raised a warning.
    Warning,
    /// A probe result was measured.
    Probe,
    /// Firmware selected a tool.
    ToolChange,
    /// A board began a new firmware generation.
    BoardRestart,
    /// Pacing withheld further grants.
    Held,
}

/// A point or interval on the timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TimelineMarker {
    /// Type displayed in the timeline.
    pub kind: MarkerKind,
    /// First simulated microsecond.
    #[ts(type = "number")]
    pub sim_time_us: u64,
    /// End of an interval. A current hold has no end.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub until_us: Option<u64>,
    /// Stable reference for the event, such as a tool, board generation or hold cause.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Human-readable description when the reference alone is insufficient.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// Elapsed wall microseconds, measured independently of simulated time.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub wall_duration_us: Option<u64>,
    /// The end of this hold fell outside the available history.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_truncated: Option<bool>,
}

/// The requested window of the playback timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PlaybackDensity {
    /// Inclusive start, in simulated microseconds.
    #[ts(type = "number")]
    pub from_us: u64,
    /// Inclusive end, in simulated microseconds.
    #[ts(type = "number")]
    pub to_us: u64,
    /// Width of each bin, in simulated microseconds.
    #[ts(type = "number")]
    pub bin_us: u64,
    /// Counts in order from `from_us`.
    pub bins: Vec<DensityBin>,
    /// Events and intervals in the range.
    pub markers: Vec<TimelineMarker>,
}
