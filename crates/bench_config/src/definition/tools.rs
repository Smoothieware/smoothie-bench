//! Tool mounts (spec 03 3.5). The tool library itself (`tools/tools.toml`) is spec 05 and not part of the definition.
use super::pins::PinRef;
use bench_types::{LinkId, ToolId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Tool kinds a mount may accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// Single point turning or forming tool.
    Turning,
    /// Flat end mill.
    Endmill,
    /// Ball end mill.
    BallEndmill,
    /// Bull-nose end mill.
    BullnoseEndmill,
    /// Drill.
    Drill,
    /// V-bit.
    VBit,
    /// Engraver.
    Engraver,
    /// Face mill.
    FaceMill,
    /// FDM nozzle.
    Extruder,
    /// Laser head.
    Laser,
    /// Pen.
    Pen,
    /// Vacuum nozzle.
    Vacuum,
    /// Mechanical gripper.
    Gripper,
    /// Touch probe held as a tool.
    ProbeTip,
    /// Camera held as a tool.
    Camera,
}

/// Selects the active mount from a pin level (spec 03 3.17: `selected_when = { pin = "PB5", level = true }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolSelector {
    /// Pin whose level selects the mount.
    pub pin: PinRef,
    /// Physical level meaning "selected".
    pub level: bool,
}

/// Where tools attach and what they can hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolMount {
    /// Mount id (`spindle`, `extruder_1`, `laser_head`, `pen`, ...).
    pub mount_id: String,
    /// Link carrying the mount.
    pub attached_to: LinkId,
    /// Tool kinds that may be loaded (default none).
    #[serde(default)]
    pub accepts: Vec<ToolKind>,
    /// Tool loaded at start, from the tool library.
    #[serde(default)]
    pub default_tool: Option<ToolId>,
    /// Direction the tool points in the mount frame, dimensionless (default `[0, 0, -1]`).
    #[serde(default = "default_tool_axis")]
    pub tool_axis: [f64; 3],
    /// Pin-based selection when several mounts share a head.
    #[serde(default)]
    pub selected_when: Option<ToolSelector>,
}

fn default_tool_axis() -> [f64; 3] {
    [0.0, 0.0, -1.0]
}
