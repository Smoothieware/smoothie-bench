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
    /// Identity of the fitted assembly, distinct from its cutter model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub assembly_id: Option<String>,
    /// Workshop purchase that supplied the assembly, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub workshop_item_id: Option<String>,
    /// Tool stored in the slot.
    #[serde(default)]
    pub tool_id: Option<ToolId>,
    /// Whether the slot holds its tool at start (default false).
    #[serde(default)]
    pub occupied: bool,
}

/// Travel needed to clear a fork opening towards decreasing rack Y.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ForkClearance {
    /// Lateral travel until the flange clears both jaws, mm.
    pub escape_mm: f64,
    /// Axial travel until the socket clears the pull stud, mm.
    pub withdraw_mm: f64,
    /// Maximum height error while sliding through the groove, mm.
    pub axial_mm: f64,
}

/// Controller selections keyed by stable pocket id, independent of physical order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolSelection {
    /// Each pocket has one non-negative controller number.
    pub numbers: std::collections::BTreeMap<String, i16>,
    /// A separate controller value requesting an empty spindle.
    pub unload: i16,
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
    /// Omitted only for legacy definitions with implicit numbering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub selection: Option<ToolSelection>,
    /// Drawbar output.
    #[serde(default)]
    pub drawbar_pin: Option<PinRef>,
    /// Tool-present sensor pin.
    #[serde(default)]
    pub tool_present_input: Option<PinRef>,
    /// A motor that works the drawbar in place of `drawbar_pin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub drawbar_motor: Option<DrawbarMotor>,
    /// `peripheral_id` of the spindle it serves.
    pub spindle: String,
    /// Completion rule (default `tool_change_record`).
    #[serde(default)]
    pub sequence_hint: ToolChangeSequence,
    /// Sliding holder clearance for open forks. Absent for direct-grip pockets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fork: Option<ForkClearance>,
    /// Maximum radial error and default axial error at the slot, mm (default 1.5).
    #[serde(default)]
    pub slot_tolerance_mm: Option<f64>,
    /// Distance an open spindle may move with a tool inside, mm (default 2).
    #[serde(default)]
    pub release_move_tolerance_mm: Option<f64>,
    /// Wait for the tool-present input after a clamp, seconds (default 30).
    #[serde(default)]
    pub tool_present_timeout_s: Option<f64>,
}

/// A motor-driven drawbar (tool clamp).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct DrawbarMotor {
    /// Board-local motor number.
    pub actuator: u8,
    /// The collet is open while the motor's travel since power-on is below this, mm.
    pub released_below: f64,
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

impl ToolChangerDefinition {
    /// Controller number of a pocket. Only legacy files use positional or t0 numbering.
    #[must_use]
    pub fn tool_number(&self, index: usize) -> Option<i16> {
        let slot = self.slots.get(index)?;
        if let Some(selection) = &self.selection {
            return selection.numbers.get(&slot.slot_id).copied();
        }
        if self.slots.first()?.slot_id == "t0" {
            return slot.slot_id.strip_prefix('t')?.parse::<i16>().ok().filter(|n| *n >= 0);
        }
        i16::try_from(index + 1).ok()
    }

    /// The physical index for a request. Unloading never identifies a pocket.
    #[must_use]
    pub fn selected_pocket(&self, number: i16) -> Option<usize> {
        (0..self.slots.len()).find(|&index| self.tool_number(index) == Some(number))
    }

    /// Legacy motor-driven boards report -1 for an empty collet.
    #[must_use]
    pub fn is_unload(&self, number: i16) -> bool {
        if let Some(selection) = &self.selection {
            return number == selection.unload;
        }
        (number == -1 && self.drawbar_motor.is_some()) || (number == 0 && self.selected_pocket(0).is_none())
    }

    /// Firmware switch suffix and pin for each bench-driven feedback line.
    /// Older definitions can also specify a standalone tool-present switch.
    pub(crate) fn feedback_pins<'a>(
        &'a self,
        inputs: &'a [super::InputDefinition],
    ) -> impl Iterator<Item = (String, &'a PinRef, bool)> {
        use super::InputKind;
        let legacy = self.tool_present_input.iter().map(|pin| ("tool_present".to_owned(), pin, true));
        legacy.chain(inputs.iter().filter_map(move |input| {
            let changer_id = match &input.kind {
                InputKind::ToolPresent { changer_id } | InputKind::ToolClamped { changer_id } => changer_id,
                _ => return None,
            };
            (changer_id == &self.peripheral_id)
                .then(|| (format!("feedback_{}", input.input_id.as_str()), &input.pin, input.active_level))
        }))
    }
}
