//! Bench-driven firmware inputs (spec 03 3.7.1): exactly the pins that receive `InputOverride` records.
use super::ids::InputId;
use super::pins::PinRef;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What decides an input's level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum InputKind {
    /// An endstop (spec 03 3.12.1).
    Endstop {
        /// `endstop_id`.
        endstop_id: String,
    },
    /// A probe or tool setter (spec 03 3.12.2).
    Probe {
        /// `probe_id`.
        probe_id: String,
    },
    /// Follows the spindle's tool state.
    ToolPresent {
        /// `peripheral_id` of the tool changer.
        changer_id: String,
    },
    /// Follows the drawbar state.
    ToolClamped {
        /// `peripheral_id` of the tool changer.
        changer_id: String,
    },
    /// Follows the extruder's remaining filament.
    FilamentRunout {
        /// `peripheral_id` of the extruder.
        extruder_id: String,
    },
    /// Active while the vacuum nozzle holds a body.
    VacuumPressure {
        /// `peripheral_id` of the gripper.
        gripper_id: String,
    },
    /// Active-high following error from the listed motion drives on this board.
    ServoAlarm {
        /// Board-local motor numbers sharing the fault line.
        actuators: Vec<u8>,
    },
    /// A limit switch on a motor that is not a machine axis (a motor-driven tool clamp): active while the
    /// motor's travel since power-on is at or past `at_or_above`.
    MotorSwitch {
        /// Board-local motor number.
        actuator: u8,
        /// Motor travel, mm.
        at_or_above: f64,
    },
    /// A sensor beside the spindle that sees a tool standing in the changer slot the spindle is over.
    SlotOccupied {
        /// `peripheral_id` of the tool changer.
        changer_id: String,
    },
    /// Toggled from the UI.
    DoorClosed,
    /// Manual switch toggled from the UI.
    Static {
        /// Current level.
        level: bool,
    },
}

/// One bench-driven input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct InputDefinition {
    /// Input id.
    pub input_id: InputId,
    /// Board and pin the firmware reads.
    pub pin: PinRef,
    /// Electrical level when the input is active (true = high).
    pub active_level: bool,
    /// Switch delay, µs; `None` = kind default (see [`InputDefinition::latency_us`]).
    #[serde(default)]
    pub latency_us: Option<u32>,
    /// Level source.
    pub kind: InputKind,
}

impl InputDefinition {
    /// Default latency of endstops, µs.
    pub const ENDSTOP_LATENCY_US: u32 = 50;

    /// Effective switch delay in µs: the configured value, else 50 for endstops and 0 for everything else.
    #[must_use]
    pub fn latency_us(&self) -> u32 {
        self.latency_us.unwrap_or(match self.kind {
            InputKind::Endstop { .. } => Self::ENDSTOP_LATENCY_US,
            _ => 0,
        })
    }
}
