//! Power-on state of a machine (spec 03 3.2.3).
use crate::bindings::{pin_key, PinKey};
use crate::sensors::inputs::override_level;
use crate::state::{
    ActuatorState, BoardRuntime, EndstopState, InputState, MachineState, PeripheralData, PeripheralState,
    ProbeState, Trust,
};
use crate::tree::KinematicTree;
use bench_config::definition::{InputDefinition, InputKind};
use bench_config::MachineDefinition;
use bench_types::{BoardId, Epoch, Isometry3, SimTime};
use glam::DVec3;

pub(crate) fn input_board(input: &InputDefinition, default_board: &BoardId) -> BoardId {
    input.pin.board.clone().unwrap_or_else(|| default_board.clone())
}

/// Power-on state. An actuator without a configured power-on position starts where the firmware assumes it is
/// (`firmware_origin`, per binding).
pub(crate) fn initial_state(
    def: &MachineDefinition,
    boards: &[BoardId],
    default_board: &BoardId,
    tree: &KinematicTree,
    outputs: usize,
    firmware_origin: &[f64],
) -> MachineState {
    let actuators = def
        .actuators
        .iter()
        .zip(firmware_origin)
        .map(|(binding, &origin)| {
            let board = binding.board.clone().unwrap_or_else(|| default_board.clone());
            let base = if &board == default_board {
                def.power_on
                    .seeded_actuator_positions
                    .as_ref()
                    .and_then(|seeded| seeded.position(binding.actuator))
                    .or_else(|| {
                        def.power_on
                            .actuator_positions
                            .iter()
                            .find(|(actuator, _)| *actuator == binding.actuator)
                            .map(|(_, position)| *position)
                    })
                    .unwrap_or(origin)
            } else {
                origin
            };
            ActuatorState {
                board,
                actuator: binding.actuator,
                steps: 0,
                base_position: base,
                position: base,
                last_direction_forward: true,
                step_total_forward: 0,
                step_total_backward: 0,
                steps_per_unit: binding.steps_per_unit.unwrap_or(0.0),
                steps_per_unit_declared: false,
                firmware_step_offset: 0,
            }
        })
        .collect();
    let inputs = def
        .inputs
        .iter()
        .map(|input| {
            let active = match &input.kind {
                InputKind::DoorClosed | InputKind::ToolClamped { .. } => true,
                InputKind::ToolPresent { .. } => def.tools.first().is_some_and(|t| t.default_tool.is_some()),
                _ => false,
            };
            let pin = match pin_key(&input.pin.pin) {
                Some((PinKey::Gpio(pin), _)) => Some(pin),
                _ => None,
            };
            InputState {
                input_id: input.input_id.clone(),
                board: input_board(input, default_board),
                pin,
                active,
                level: override_level(input, active),
                authority: crate::state::InputAuthority::default(),
                written_at: None,
                firmware_read: None,
            }
        })
        .collect();
    MachineState {
        frame_impact: None,
        time: SimTime::ZERO,
        epoch: Epoch(0),
        boards: boards
            .iter()
            .map(|board| BoardRuntime {
                board: board.clone(),
                generation: None,
                trust: Trust::Ok,
                dropped: 0,
                steps_since_check: 0,
                unbound_steps: 0,
                unbound_pin_events: 0,
                unbound_pins: Vec::new(),
                inputs_checked: false,
                ignored_events: 0,
            })
            .collect(),
        actuators,
        solver_outputs: vec![0.0; outputs],
        axis_positions: vec![0.0; def.axes.len()],
        firmware_offset: vec![0.0; def.axes.len()],
        homing_shift: vec![0.0; def.axes.len()],
        homed: vec![def.power_on.homed; def.axes.len()],
        joint_values: vec![0.0; tree.joints().len()],
        link_poses: vec![Isometry3::IDENTITY; tree.links().len()],
        tool_pose: Isometry3::IDENTITY,
        tool_in_part: Isometry3::IDENTITY,
        rest_tool_in_part: Isometry3::IDENTITY,
        tool_axis_part: DVec3::new(0.0, 0.0, -1.0),
        pose_valid: true,
        peripherals: def
            .peripherals
            .iter()
            .map(|p| PeripheralState {
                peripheral_id: p.peripheral_id().to_owned(),
                data: PeripheralData::initial(p),
            })
            .collect(),
        parts: crate::pnp::PartsState::new(&def.peripherals),
        selected_tool_number: None,
        loaded_slot: None,
        assemblies: Vec::new(),
        drawbar_fraction: 0.0,
        active_tool: def.tools.first().and_then(|t| t.default_tool.clone()),
        endstops: def
            .endstops
            .iter()
            .map(|e| EndstopState { endstop_id: e.endstop_id.clone(), triggered: false })
            .collect(),
        probes: def
            .probes
            .iter()
            .map(|p| ProbeState { probe_id: p.probe_id.clone(), triggered: false })
            .collect(),
        inputs,
        last_snapshot_check: None,
    }
}
