//! `MachineState` (spec 03 section 3.9, plan 03 step 3.6): the runtime state of one machine. It is `Clone` and
//! small (no meshes), so a snapshot clones it. The definition is persisted separately; the state is runtime only.
use bench_config::definition::{InputId, PeripheralDefinition};
use bench_ingest::event::Generation;
use bench_types::{ActuatorId, BoardId, Epoch, Isometry3, PinIndex, SimTime, ToolId};
use glam::DVec3;

/// How far the bench trusts its step counts for one board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Trust {
    /// Every step since the last full-state record was seen.
    Ok,
    /// Events were dropped; the next full-state record resynchronises the counts.
    Degraded,
}

/// Per-board runtime facts.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BoardRuntime {
    /// The board.
    pub board: BoardId,
    /// Current firmware generation (`None` before the first event).
    pub generation: Option<Generation>,
    /// Count trust.
    pub trust: Trust,
    /// Sum of `Dropped` counts in this generation.
    pub dropped: u64,
    /// Steps of this board's actuators since its last full-state record (or generation start).
    pub steps_since_check: u64,
    /// Steps of actuators that have no binding in the definition.
    pub unbound_steps: u64,
    /// Pin and duty records on pins without a binding (counted, not warned).
    pub unbound_pin_events: u64,
    /// Distinct pins that had a level record without a binding, in order of first record (each logged once).
    pub unbound_pins: Vec<PinIndex>,
    /// The inputs were checked against this generation's pin declarations.
    pub inputs_checked: bool,
    /// Events the model does not use (`NetSteps`, unexpected kinds), counted.
    pub ignored_events: u64,
}

/// One bound actuator (one entry per `MachineDefinition::actuators` binding, same order).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActuatorState {
    /// Board that drives it.
    pub board: BoardId,
    /// Index on that board.
    pub actuator: ActuatorId,
    /// Net steps since the board's current firmware generation started (bench accumulated).
    pub steps: i64,
    /// Physical coordinate (mm or degrees) when `steps` was zero: power-on position, rebased at each new
    /// generation so that a restart does not move the machine.
    pub base_position: f64,
    /// Physical coordinate: `base_position + direction_sign · steps / (steps_per_unit · gear_ratio)`.
    pub position: f64,
    /// Direction of the last step.
    pub last_direction_forward: bool,
    /// Forward steps in this generation.
    pub step_total_forward: u64,
    /// Backward steps in this generation.
    pub step_total_backward: u64,
    /// Steps per mm or degree in use (declared by the firmware when known, else the definition's; 0 = unknown).
    pub steps_per_unit: f64,
    /// Whether `steps_per_unit` comes from the firmware's declaration.
    pub steps_per_unit_declared: bool,
    /// Firmware position minus bench steps, adopted when the firmware's position jumps with no steps (homing
    /// or `G92`-style resets, spec 03 3.13).
    pub firmware_step_offset: i64,
}

/// Which source controls a bench-driven pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum InputAuthority {
    /// Drive the machine model's state.
    #[default]
    Model,
    /// Drive the user's requested electrical level.
    User(bool),
    /// Let the firmware determine the pin's idle level.
    FirmwareIdle,
}

/// Last level written to a bench-driven input (spec 03 3.7.1).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InputState {
    /// Input id.
    pub input_id: InputId,
    /// Board whose firmware reads it.
    pub board: BoardId,
    /// Pin index (`None` when the pin is not a GPIO name).
    pub pin: Option<PinIndex>,
    /// Whether the input is active (endstop pressed, probe touching, door closed).
    pub active: bool,
    /// Electrical level last written with an `InputOverride`.
    pub level: bool,
    /// Source controlling the physical pin.
    pub authority: InputAuthority,
    /// When it was last written.
    pub written_at: Option<SimTime>,
    /// Level the firmware last reported reading (`InputApplied`), `None` after a release or before any read.
    pub firmware_read: Option<bool>,
}

/// An endstop's trigger state (virtual endstops, spec 03 3.12).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EndstopState {
    /// Endstop id.
    pub endstop_id: String,
    /// Triggered.
    pub triggered: bool,
}

/// A probe's trigger state (computed by phase 10; false until then).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProbeState {
    /// Probe id.
    pub probe_id: String,
    /// Triggered.
    pub triggered: bool,
}

/// One peripheral's state (same order as `MachineDefinition::peripherals`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeripheralState {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Kind-specific data.
    pub data: PeripheralData,
}

/// Kind-specific peripheral state (spec 03 3.9), produced by the peripheral models (`peripherals`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PeripheralData {
    /// Spindle.
    Spindle {
        /// Enabled.
        on: bool,
        /// Direction (`M3` clockwise).
        clockwise: bool,
        /// Commanded speed, rpm.
        rpm_target: f64,
        /// Modelled speed, rpm (first-order lag toward the target, spec 03 3.11).
        rpm_actual: f64,
        /// The actual speed is within 10 % of a non-zero target: cutting is allowed.
        cutting_ready: bool,
    },
    /// Extruder.
    Extruder {
        /// Net filament fed since power-on, mm.
        filament_fed_mm: f64,
        /// Filament left on the spool, mm.
        filament_left_mm: f64,
        /// Hot end above the extrusion temperature.
        hot: bool,
        /// Currently retracted.
        retracted: bool,
        /// Volumetric flow, mm³/s (forward feed over the last flow window).
        flow_mm3_per_s: f64,
        /// Filament was fed forward while the hot end was below its extrusion temperature (reset when hot).
        cold_extrusion: bool,
    },
    /// Heater (from the firmware's `Temp` records, never computed by the bench).
    Heater {
        /// Measured temperature, °C.
        celsius: f32,
        /// Target when known, °C.
        target_known: Option<f32>,
        /// Heater output level 0..1.
        level: f32,
        /// Whether the firmware has reported a temperature yet (`celsius` is 0 until then).
        reported: bool,
    },
    /// Fan.
    Fan {
        /// Duty 0..1.
        duty: f32,
        /// Modelled speed (duty times the definition's maximum), rpm.
        rpm: f64,
    },
    /// Laser.
    Laser {
        /// Enabled.
        on: bool,
        /// Commanded power, W.
        power_w: f64,
        /// Emitting (on with power above zero).
        firing: bool,
    },
    /// Relay.
    Relay {
        /// Energised.
        on: bool,
    },
    /// Tool changer.
    ToolChanger {
        /// Drawbar released (tool unclamped).
        drawbar_open: bool,
        /// Tool in the spindle (M9 completes the model).
        loaded_tool: Option<ToolId>,
        /// Tools lost from the open spindle, with the position (machine frame, mm) where they came out.
        dropped: Vec<(ToolId, [f64; 3])>,
    },
    /// Gripper.
    Gripper {
        /// Vacuum on.
        vacuum_on: bool,
    },
    /// Servo.
    Servo {
        /// Angle from the calibration table, degrees.
        angle_deg: f64,
        /// Raw duty 0..1.
        duty: f32,
    },
    /// Feeder.
    Feeder {
        /// Advance pulses seen.
        advances: u32,
    },
    /// Sensor.
    Sensor {
        /// Level.
        level: bool,
    },
}

impl PeripheralData {
    /// Power-on state of a peripheral.
    #[must_use]
    pub fn initial(definition: &PeripheralDefinition) -> Self {
        match definition {
            PeripheralDefinition::Spindle(_) => Self::Spindle {
                on: false,
                clockwise: true,
                rpm_target: 0.0,
                rpm_actual: 0.0,
                cutting_ready: false,
            },
            PeripheralDefinition::Extruder(e) => Self::Extruder {
                filament_fed_mm: 0.0,
                filament_left_mm: e.spool.length_mm,
                hot: false,
                retracted: false,
                flow_mm3_per_s: 0.0,
                cold_extrusion: false,
            },
            PeripheralDefinition::Heater(_) => {
                Self::Heater { celsius: 0.0, target_known: None, level: 0.0, reported: false }
            }
            PeripheralDefinition::Fan(_) => Self::Fan { duty: 0.0, rpm: 0.0 },
            PeripheralDefinition::Laser(_) => Self::Laser { on: false, power_w: 0.0, firing: false },
            PeripheralDefinition::Relay(_) => Self::Relay { on: false },
            PeripheralDefinition::ToolChanger(_) => {
                Self::ToolChanger { drawbar_open: false, loaded_tool: None, dropped: Vec::new() }
            }
            PeripheralDefinition::Gripper(_) => Self::Gripper { vacuum_on: false },
            PeripheralDefinition::Servo(_) => Self::Servo { angle_deg: 0.0, duty: 0.0 },
            PeripheralDefinition::Feeder(_) => Self::Feeder { advances: 0 },
            PeripheralDefinition::Sensor(_) => Self::Sensor { level: false },
        }
    }
}

/// Result of the last full-state comparison (spec 03 3.13).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotCheck {
    /// Time of the full-state record.
    pub time: SimTime,
    /// Board that sent it.
    pub board: BoardId,
    /// Largest difference between the firmware's axis values and the model's firmware-frame axis values, mm or
    /// degrees (after adopting a homing jump).
    pub max_axis_error: f64,
    /// Firmware positions equal the bench's counts (after the firmware step offset).
    pub positions_match: bool,
    /// Firmware forward and backward totals equal the bench's.
    pub totals_match: bool,
    /// What the bench did about differences.
    pub outcome: SnapshotOutcome,
}

/// How a full-state comparison was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SnapshotOutcome {
    /// Counts and totals equal the bench's.
    Matched,
    /// The firmware's position jumped while no steps happened (homing or position reset); the firmware step
    /// offset absorbed it and the machine did not move.
    PositionJump,
    /// The bench adopted the firmware's counts or totals (loss or mismatch).
    Adopted,
}

/// The latest blocked pulse, including the direction in joint coordinates.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FrameImpact {
    /// Pulse timestamp.
    pub time: SimTime,
    /// Index in the machine tree.
    pub joint: Option<usize>,
    /// Moving towards increasing joint values.
    pub positive: bool,
    /// A feedback drive tripped.
    pub servo: bool,
}

/// The machine's runtime state.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MachineState {
    /// Last blocked pulse, retained across snapshot intervals.
    pub frame_impact: Option<FrameImpact>,
    /// Time of the last applied event.
    pub time: SimTime,
    /// Incremented by every `reset`.
    pub epoch: Epoch,
    /// Per-board facts.
    pub boards: Vec<BoardRuntime>,
    /// One entry per actuator binding.
    pub actuators: Vec<ActuatorState>,
    /// Solver outputs (physical), in solver layout order.
    pub solver_outputs: Vec<f64>,
    /// Logical axis values in the machine frame (physical), per definition axis.
    pub axis_positions: Vec<f64>,
    /// Homing offset per definition axis: physical axis value minus the firmware's axis value, from the last
    /// full-state record (spec 03 3.13 `homing_offset`; 0 before the first record).
    pub firmware_offset: Vec<f64>,
    /// Per axis, the step-count frame minus the firmware's own frame once the home endstop completed a homing
    /// cycle (spec 03 3.13): the firmware sets its position there without any step. Zero before that, and when
    /// the full-state records carry the jump themselves.
    pub homing_shift: Vec<f64>,
    /// Whether each axis is homed.
    pub homed: Vec<bool>,
    /// Joint values (mm or degrees), per tree joint.
    pub joint_values: Vec<f64>,
    /// Link poses in the machine frame, per tree link (root first).
    pub link_poses: Vec<Isometry3>,
    /// Tool tip pose in the machine frame.
    pub tool_pose: Isometry3,
    /// Tool tip pose in the part frame.
    pub tool_in_part: Isometry3,
    /// `tool_in_part` as the machine stood at power-on, before any motion: where stock can be put within reach.
    pub rest_tool_in_part: Isometry3,
    /// Tool direction in the part frame (unit vector).
    pub tool_axis_part: DVec3,
    /// False after the solver rejected the actuator values (the previous pose is kept).
    pub pose_valid: bool,
    /// Peripheral states, per definition peripheral.
    pub peripherals: Vec<PeripheralState>,
    /// Tool number from the last `M6 T` record.
    pub selected_tool_number: Option<i16>,
    /// One-based workshop pocket of the loaded assembly, rebuilt from the changer checkpoint.
    #[serde(skip)]
    pub loaded_slot: Option<u16>,
    /// Physical inventory reconstructed from pocket ownership.
    #[serde(skip)]
    pub assemblies: Vec<bench_types::snapshot::ToolAssemblyView>,
    /// Normalized stroke, 0 at clamp and 1 at full release.
    #[serde(skip)]
    pub drawbar_fraction: f64,
    /// Pick and place parts.
    pub parts: crate::pnp::PartsState,
    /// Tool in use (set by the tool changer model, M9; the default tool until then).
    pub active_tool: Option<ToolId>,
    /// Endstops, per definition endstop.
    pub endstops: Vec<EndstopState>,
    /// Probes, per definition probe.
    pub probes: Vec<ProbeState>,
    /// Bench-driven inputs, per definition input.
    pub inputs: Vec<InputState>,
    /// Last full-state comparison.
    pub last_snapshot_check: Option<SnapshotCheck>,
}

impl MachineState {
    /// Where the firmware believes `axis` is (index into the definition's axes), mm or degrees.
    #[must_use]
    pub fn firmware_position(&self, axis: usize) -> f64 {
        let at = |values: &[f64]| values.get(axis).copied().unwrap_or_default();
        at(&self.axis_positions) - at(&self.firmware_offset) - at(&self.homing_shift)
    }
}

impl MachineState {
    /// The runtime facts of `board`.
    #[must_use]
    pub fn board(&self, board: &BoardId) -> Option<&BoardRuntime> {
        self.boards.iter().find(|b| &b.board == board)
    }

    /// The state of a peripheral by id.
    #[must_use]
    pub fn peripheral(&self, id: &str) -> Option<&PeripheralData> {
        self.peripherals.iter().find(|p| p.peripheral_id == id).map(|p| &p.data)
    }
}
