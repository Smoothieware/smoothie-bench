//! Logical axes, actuator bindings and the power-on state (spec 03 3.2.1 to 3.2.3).
use bench_types::{ActuatorId, AxisId, BoardId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Linear or rotary axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum AxisKind {
    /// Values in mm.
    Linear,
    /// Values in degrees.
    Rotary,
}

/// Direction the axis homes towards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HomeDirection {
    /// Homes to the minimum end.
    Min,
    /// Homes to the maximum end.
    Max,
    /// Not homed.
    None,
}

/// A logical machine coordinate (what G-code calls X).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct AxisDefinition {
    /// Axis letter: `x`, `y`, `z`, `a`, `b`, `c`, `u`, `v`, `w`.
    pub axis_id: AxisId,
    /// Linear (mm) or rotary (degrees).
    pub kind: AxisKind,
    /// Lower travel limit, mm or degrees.
    pub min: f64,
    /// Upper travel limit, mm or degrees.
    pub max: f64,
    /// Axis value when its endstop triggers, mm or degrees.
    pub home_position: f64,
    /// Homing direction.
    pub home_direction: HomeDirection,
    /// mm/s or deg/s; display and warnings only (the firmware decides the actual speed).
    pub max_speed: f64,
    /// mm/s² or deg/s²; display and warnings only.
    pub max_acceleration: f64,
    /// Continuous rotary axis (default false).
    #[serde(default)]
    pub rotary_wraps: bool,
}

/// Unit of an actuator's position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ActuatorUnit {
    /// mm (default).
    #[default]
    Millimetre,
    /// Degrees.
    Degree,
}

/// What an actuator does in the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum ActuatorRole {
    /// Drives one logical axis directly (Cartesian).
    Motion {
        /// The axis.
        axis: AxisId,
    },
    /// Feeds an input slot of the solver (CoreXY: 0 or 1; delta: tower 0, 1, 2).
    Coupled {
        /// Solver input slot.
        solver_input: u8,
    },
    /// Filament drive of an extruder peripheral.
    Extruder {
        /// `peripheral_id` of the extruder.
        extruder_id: String,
    },
    /// Conveyor, feeder, paste syringe, tool magazine rotation.
    Auxiliary {
        /// Free label.
        name: String,
    },
}

/// Binds a firmware actuator of one board to its role (spec 03 3.2.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ActuatorBinding {
    /// Board that drives it; `None` means the machine's only board.
    #[serde(default)]
    pub board: Option<BoardId>,
    /// Smoothie index on that board: 0 alpha, 1 beta, 2 gamma, 3 delta, 4 epsilon, 5 zeta.
    pub actuator: ActuatorId,
    /// Role in the machine.
    pub role: ActuatorRole,
    /// Design steps per mm (or per degree); `None` = only the firmware's `Declare` value is known.
    #[serde(default)]
    pub steps_per_unit: Option<f64>,
    /// +1 or −1 after the firmware's own inversion, for mechanical mirroring (default +1).
    #[serde(default = "default_direction_sign")]
    pub direction_sign: i8,
    /// Unit of the actuator position (default millimetre).
    #[serde(default)]
    pub unit: ActuatorUnit,
    /// Extra reduction for rotary actuators, dimensionless (default 1.0).
    #[serde(default = "default_gear_ratio")]
    pub gear_ratio: f64,
}

fn default_direction_sign() -> i8 {
    1
}

fn default_gear_ratio() -> f64 {
    1.0
}

/// Initial physical state of the machine (spec 03 3.2.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct PowerOnDefinition {
    /// Physical actuator positions at power-on, in actuator units (mm or degrees); default empty (all zero).
    pub actuator_positions: Vec<(ActuatorId, f64)>,
    /// Optional seeded positions replace the fixed position for each listed actuator.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub seeded_actuator_positions: Option<SeededActuatorPositions>,
    /// Whether the machine starts homed (default false).
    pub homed: bool,
    /// The firmware assumes position zero at boot (default true).
    pub assumed_firmware_zero: bool,
}

impl Default for PowerOnDefinition {
    fn default() -> Self {
        Self {
            actuator_positions: Vec::new(),
            seeded_actuator_positions: None,
            homed: false,
            assumed_firmware_zero: true,
        }
    }
}

/// Reproducible, mechanically hidden start coordinates in actuator units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SeededActuatorPositions {
    /// Seed for this machine's power-on pose.
    pub seed: u32,
    /// Each row gives the actuator, inclusive lower bound and exclusive upper bound.
    pub ranges: Vec<(ActuatorId, f64, f64)>,
}

impl SeededActuatorPositions {
    /// Samples independently by actuator so changing another range does not move this actuator.
    #[must_use]
    pub fn position(&self, actuator: ActuatorId) -> Option<f64> {
        let (_, lower, upper) = *self.ranges.iter().find(|row| row.0 == actuator)?;
        // SplitMix64, with a separate input for each seed and actuator pair.
        let mut sample =
            (u64::from(self.seed) << 8 | u64::from(actuator.0)).wrapping_add(0x9e37_79b9_7f4a_7c15);
        sample = (sample ^ (sample >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        sample = (sample ^ (sample >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let fraction = ((sample ^ (sample >> 31)) >> 11) as f64 / 9_007_199_254_740_992.0;
        Some((lower + (upper - lower) * fraction).min(upper.next_down()))
    }
}
