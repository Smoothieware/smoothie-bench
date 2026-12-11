//! Tool changers, grippers, feeders and sensors (spec 03 3.6). Spec 03 gives only the field lists in comments for
//! `ToolSlot`, `ToolChangeSequence`, `FeederDefinition` and `SensorDefinition`; their fields here are the minimal
//! reading of those comments and of spec 05 (feeder count and advance pin).
use super::ids::InputId;
use super::pins::PinRef;
use bench_types::{LinkId, ToolId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Tool changer mechanism.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ToolChangerKind {
    /// Rotating carousel.
    Carousel,
    /// Linear rack.
    RackLinear,
    /// A drawer: one row of slots along Y at the side of the table, pulled out for the change.
    Drawer,
    /// A small turret: slots on a compact circle that is much smaller than a carousel.
    Turret,
    /// The operator changes the tool during a pause.
    ManualPause,
}

/// How a complete tool change is recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ToolChangeSequence {
    /// The firmware's `ToolChange` record (default).
    #[default]
    ToolChangeRecord,
    /// Drawbar release and clamp at a slot position.
    DrawbarCycle,
}

/// One slot of a tool changer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolSlot {
    /// Slot id.
    pub slot_id: String,
    /// Slot position in the machine frame, mm.
    pub position_mm: [f64; 3],
    /// Tool stored in the slot.
    #[serde(default)]
    pub tool_id: Option<ToolId>,
    /// Whether the slot holds its tool at start (default false).
    #[serde(default)]
    pub occupied: bool,
}

/// An automatic or manual tool changer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolChangerDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Mechanism.
    pub kind: ToolChangerKind,
    /// Slots.
    #[serde(default)]
    pub slots: Vec<ToolSlot>,
    /// Drawbar output.
    #[serde(default)]
    pub drawbar_pin: Option<PinRef>,
    /// Tool-present sensor pin.
    #[serde(default)]
    pub tool_present_input: Option<PinRef>,
    /// `peripheral_id` of the spindle it serves.
    pub spindle: String,
    /// Completion rule (default `tool_change_record`).
    #[serde(default)]
    pub sequence_hint: ToolChangeSequence,
    /// XY distance from a slot centre that counts as at the slot, mm (default 1.5).
    #[serde(default)]
    pub slot_tolerance_mm: Option<f64>,
    /// Distance an open spindle may move with a tool inside, mm (default 2).
    #[serde(default)]
    pub release_move_tolerance_mm: Option<f64>,
    /// Wait for the tool-present input after a clamp, seconds (default 30).
    #[serde(default)]
    pub tool_present_timeout_s: Option<f64>,
}

/// A vacuum nozzle or mechanical gripper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct GripperDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Vacuum pump output.
    #[serde(default)]
    pub vacuum_pin: Option<PinRef>,
    /// Valve output.
    #[serde(default)]
    pub valve_pin: Option<PinRef>,
    /// mm.
    pub nozzle_diameter_mm: f64,
    /// g.
    pub max_part_mass_g: f64,
    /// Tool mount of the nozzle.
    pub tool_mount: String,
    /// Where parts are meant to be put down (nozzle tip at release, machine frame, mm); default none.
    #[serde(default)]
    pub place_targets_mm: Vec<[f64; 3]>,
    /// Makes this a mechanical gripper closed by `vacuum_pin`: the part widths it can hold, `[min, max]` mm.
    #[serde(default)]
    pub jaw_range_mm: Option<[f64; 2]>,
    /// Largest lateral error of a release beside its target that passes, mm.
    #[serde(default = "default_place_tolerance_mm")]
    pub place_tolerance_mm: f64,
    /// Largest release height above a target that passes, mm.
    #[serde(default = "default_max_drop_mm")]
    pub max_drop_mm: f64,
    /// Wanted part rotation about Z at each placement target, in order, degrees from the orientation at the
    /// pick; targets without an entry are not checked for rotation.
    #[serde(default)]
    pub place_target_yaws_deg: Vec<f64>,
    /// Largest rotation error of a release that passes, degrees.
    #[serde(default = "default_place_yaw_tolerance_deg")]
    pub place_yaw_tolerance_deg: f64,
}

fn default_place_tolerance_mm() -> f64 {
    0.1
}

fn default_max_drop_mm() -> f64 {
    2.0
}

fn default_place_yaw_tolerance_deg() -> f64 {
    2.0
}

/// Feeder type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FeederKind {
    /// Tape feeder.
    Tape,
    /// Tray.
    Tray,
}

/// A pick and place feeder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FeederDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Feeder type.
    pub kind: FeederKind,
    /// Pick position in the machine frame, mm.
    pub pick_position_mm: [f64; 3],
    /// Parts loaded at start.
    pub part_count: u32,
    /// Output that advances the feeder.
    #[serde(default)]
    pub advance_pin: Option<PinRef>,
    /// Advance cycle time, seconds (default 0).
    #[serde(default)]
    pub advance_s: f64,
    /// Width of a part across the jaws of a mechanical gripper, mm (default: unknown, any jaw holds it).
    #[serde(default)]
    pub part_width_mm: Option<f64>,
}

/// Sensor type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SensorKind {
    /// Door switch.
    DoorSwitch,
    /// Filament runout.
    FilamentRunout,
    /// Tool present.
    ToolPresent,
    /// Anything else.
    Other,
}

/// A sensor whose level the bench drives through one of `MachineDefinition.inputs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SensorDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Sensor type.
    pub kind: SensorKind,
    /// The input carrying its level.
    pub input: InputId,
}
