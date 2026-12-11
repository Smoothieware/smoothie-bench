//! Endstops, probes and workholding (spec 03 3.7).
use super::ids::InputId;
use super::pins::PinRef;
use super::tree::{Shape, Transform};
use bench_types::{ActuatorId, AxisId, LinkId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Which end of an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum AxisEnd {
    /// Minimum end.
    Min,
    /// Maximum end.
    Max,
}

/// Which position an endstop watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum EndstopBasis {
    /// The logical axis value (default).
    #[default]
    Axis,
    /// One actuator's position (delta towers); set `actuator`.
    Actuator,
}

/// An endstop switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct EndstopDefinition {
    /// Endstop id.
    pub endstop_id: String,
    /// Axis it limits.
    pub axis: AxisId,
    /// Which end.
    pub end: AxisEnd,
    /// The input whose level this endstop drives.
    pub input: InputId,
    /// `[endstops]` instance name (`minx`) for the checker and generator.
    #[serde(default)]
    pub config_instance: Option<String>,
    /// Axis value at which it triggers, mm or degrees.
    pub trigger_position: f64,
    /// Release offset, mm or degrees (default 0.05).
    #[serde(default = "default_hysteresis")]
    pub hysteresis: f64,
    /// Position watched (default axis).
    #[serde(default)]
    pub position_basis: EndstopBasis,
    /// Actuator watched when `position_basis = actuator`.
    #[serde(default)]
    pub actuator: Option<ActuatorId>,
}

/// Search past the nominal rotary home so the second switch approach can close the contacts.
pub const ROTARY_DELTA_HOME_OVERRUN_MM: f64 = 2.0;

impl EndstopDefinition {
    /// Whether this switch references one of the rotary delta's degree-valued actuators.
    #[must_use]
    pub fn is_rotary_delta_actuator(&self, definition: &super::MachineDefinition) -> bool {
        self.position_basis == EndstopBasis::Actuator
            && matches!(definition.kinematics, super::KinematicsDefinition::RotaryDelta(_))
    }

    /// Whether the switch belongs to the configured homing end. Rotary arms decrease as tool Z rises.
    #[must_use]
    pub fn is_homing_end(&self, definition: &super::MachineDefinition, axis: &super::AxisDefinition) -> bool {
        use super::HomeDirection;
        let switch_end = if self.is_rotary_delta_actuator(definition) {
            if axis.home_direction == HomeDirection::Max {
                AxisEnd::Min
            } else {
                AxisEnd::Max
            }
        } else if axis.home_direction == HomeDirection::Min {
            AxisEnd::Min
        } else {
            AxisEnd::Max
        };
        axis.home_direction != HomeDirection::None && self.end == switch_end
    }

    /// The firmware homing search distance, in the units of its planned homing move.
    #[must_use]
    pub fn homing_travel(&self, definition: &super::MachineDefinition) -> Option<f64> {
        if self.is_rotary_delta_actuator(definition) {
            return definition
                .axes
                .iter()
                .find(|axis| axis.axis_id.0 == 'z')
                .map(|axis| axis.home_position + ROTARY_DELTA_HOME_OVERRUN_MM);
        }
        if self.position_basis == EndstopBasis::Actuator {
            let tower = self.actuator.and_then(|id| {
                definition.actuators.iter().find_map(|binding| match binding.role {
                    super::ActuatorRole::Coupled { solver_input } if binding.actuator == id => {
                        Some(solver_input)
                    }
                    _ => None,
                })
            });
            if let Some(bounds) = tower.and_then(|tower| {
                definition.tree.joints.iter().find_map(|joint| match joint.value_source {
                    super::JointValueSource::DeltaCarriage { tower: source } if source == tower => {
                        joint.limits
                    }
                    _ => None,
                })
            }) {
                return Some(bounds.1 - bounds.0);
            }
        }
        definition.axes.iter().find(|axis| axis.axis_id == self.axis).map(|axis| axis.max - axis.min)
    }
}

fn default_hysteresis() -> f64 {
    0.05
}

/// How a probe senses.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum ProbeKind {
    /// Switch probe or BLTouch: triggers on any solid.
    Mechanical,
    /// Touch plate or conductive stylus: conductive materials and metal fixtures only.
    Conductive,
    /// Fixed switch the tool touches.
    ToolSetter,
    /// Triggers when a surface is within the threshold along its axis.
    Optical {
        /// mm.
        threshold_mm: f64,
    },
    /// Like optical, conductive materials only.
    Inductive {
        /// mm.
        threshold_mm: f64,
    },
}

/// Probe tip geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum ProbeTip {
    /// Ball tip.
    Sphere {
        /// mm.
        radius: f64,
    },
    /// Flat cylinder.
    Cylinder {
        /// mm.
        radius: f64,
        /// mm.
        height: f64,
    },
    /// Single point.
    Point,
}

/// A probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ProbeDefinition {
    /// Probe id.
    pub probe_id: String,
    /// Sensing kind.
    pub kind: ProbeKind,
    /// The input whose level this probe drives (`[zprobe] probe_pin` on the board).
    pub input: InputId,
    /// Tip geometry.
    pub tip: ProbeTip,
    /// A tree attachment id (`ProbeTip` probe id, marker, mount) or a tool mount id (touch probe in the spindle).
    pub attached_to: String,
    /// Signed axial distance from the configured tool reference to the spindle gauge plane.
    /// A fixed setter with this field measures the mounted tool's catalogued tip from that plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tool_length_gauge_offset_mm: Option<f64>,
    /// Mechanical pretravel before trigger, mm (default 0).
    #[serde(default)]
    pub trigger_travel_mm: f64,
    /// Deploy output for deployable probes.
    #[serde(default)]
    pub deploy_pin: Option<PinRef>,
    /// Deterministic seeded noise amplitude, mm (default 0).
    #[serde(default)]
    pub repeatability_mm: f64,
    /// Deflection allowed before a probe crash, mm (default 2.0).
    #[serde(default = "default_overtravel_mm")]
    pub overtravel_mm: f64,
    /// Contact must persist this long before the level goes active, µs (default 0).
    #[serde(default)]
    pub debounce_us: u32,
}

fn default_overtravel_mm() -> f64 {
    2.0
}

/// Workholding type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum WorkholdingKind {
    /// Machine table or build plate.
    Table,
    /// Vise.
    Vise,
    /// Fixture.
    Fixture,
    /// Rotary chuck.
    Chuck,
    /// Tilting table.
    TiltTable,
    /// Vacuum bed.
    VacuumBed,
    /// Pallet.
    Pallet,
}

/// Something that holds the stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct WorkholdingDefinition {
    /// Workholding id.
    pub workholding_id: String,
    /// Type.
    pub kind: WorkholdingKind,
    /// Link carrying it.
    pub attached_to: LinkId,
    /// Collision shape.
    pub footprint: Shape,
    /// Whether conductive and inductive probes can detect the footprint (default false).
    #[serde(default)]
    pub conductive: bool,
    /// Where the stock's part-frame origin sits (default identity).
    #[serde(default)]
    pub mount_offset: Transform,
}
