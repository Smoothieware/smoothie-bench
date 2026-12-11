//! Held-ceiling input delivery for firmware-announced homing moves.
use crate::boards::BoardTrack;
use crate::sink::ReturnOp;
use bench_config::definition::{
    ActuatorRole, AxisEnd, EndstopBasis, EndstopDefinition, HomeDirection, InputKind, KinematicsDefinition,
};
use bench_config::smoothie::arm::COREXY_MATRIX;
use bench_config::MachineDefinition;
use bench_ingest::event::EventPosition;
use bench_machine::peripherals::binding::{pin_key, PinKey};
use bench_machine::sensors::endstop::transition_value;
use bench_machine::{state::InputAuthority, Machine, MachineOutput, MachineState};
use std::collections::BTreeMap;

pub(super) const WINDOW_US: u64 = 50;

pub(super) fn queue_edge(
    boards: &mut [BoardTrack],
    definition: &MachineDefinition,
    output: &MachineOutput,
    source_event: Option<EventPosition>,
) -> bool {
    let MachineOutput::InputOverride(board, edge) = output else { return false };
    let Some(track) = boards.iter_mut().find(|track| track.board == *board) else { return false };
    if track.homing_cycle.is_none() {
        return false;
    }
    let endstop = definition.inputs.iter().any(|input| {
        matches!(input.kind, InputKind::Endstop { .. })
            && input.pin.board.as_ref().is_none_or(|owner| owner == board)
            && pin_key(&input.pin.pin).is_some_and(|(key, _)| key == PinKey::Gpio(edge.pin))
    });
    if endstop {
        track.endstop_edges.push((*edge, source_event));
    }
    endstop
}

pub(super) fn write_confirmed(
    board: &mut BoardTrack,
    pending: &mut BTreeMap<u8, Vec<ReturnOp>>,
    state: &MachineState,
    ceiling: u64,
    held_event: Option<EventPosition>,
) -> Vec<ConfirmedEdge> {
    let mut confirmed = Vec::new();
    // Preserve order for edges sharing a timestamp. An input may have been taken over since detection.
    board.endstop_edges.sort_by_key(|(edge, _)| edge.at);
    board.endstop_edges.retain(|(edge, source_event)| {
        if edge.at.0 > ceiling {
            return true;
        }
        if state.inputs.iter().any(|input| {
            input.board == board.board
                && input.pin == Some(edge.pin)
                && input.authority == InputAuthority::Model
        }) {
            pending.entry(board.slot).or_default().push(ReturnOp::SetHeldInput {
                pin: edge.pin,
                level: edge.level,
                at_us: edge.at.0,
                source_event: *source_event,
                held_event,
            });
            confirmed.push(ConfirmedEdge { pin: edge.pin, level: edge.level, at_us: edge.at.0, ceiling });
        }
        false
    });
    confirmed
}

/// An endstop edge written to the firmware at a held ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ConfirmedEdge {
    pub(super) pin: bench_types::PinIndex,
    pub(super) level: bool,
    /// Conditioned switch time.
    pub(super) at_us: u64,
    /// The held grant ceiling at which the level was written.
    pub(super) ceiling: u64,
}

/// The result row for a confirmed endstop edge, or `None` when no endstop of the definition reads the pin.
/// `position_mm` is the tool position in the machine frame (an endstop is not a part contact).
pub(super) fn result_for(
    machine: &Machine,
    board: &BoardTrack,
    edge: ConfirmedEdge,
) -> Option<bench_types::api::ProbeResult> {
    use bench_types::api::{ProbePacing, ProbeResult, ProbeSource, ProbeTiming};
    let state = machine.state();
    let endstop = machine.definition().endstops.iter().find(|endstop| {
        state.inputs.iter().any(|input| {
            input.input_id == endstop.input && input.board == board.board && input.pin == Some(edge.pin)
        })
    })?;
    let input = state.inputs.iter().find(|input| input.input_id == endstop.input)?;
    // The input keeps the last written level and its meaning; the edge level is either that or the opposite.
    let is_contact = if input.level == edge.level { input.active } else { !input.active };
    let lateness_us = edge.ceiling.saturating_sub(edge.at_us);
    let feed = board.homing_cycle.map(|cycle| f64::from(cycle.motion.feed_milli_units_s) / 1000.0);
    let travel = feed.map(|feed| feed * lateness_us as f64 / 1_000_000.0);
    Some(ProbeResult {
        index: 0,
        sim_time_us: edge.at_us,
        position_mm: state.tool_pose.translation.to_array(),
        sensor_position_mm: None,
        is_contact,
        source: ProbeSource::Endstop,
        probe_id: endstop.endstop_id.clone(),
        expected_surface_mm: None,
        deviation_mm: None,
        body_id: None,
        normal: None,
        display_normal: None,
        material: None,
        effective_resolution_um: None,
        contact_tolerance_um: None,
        tool_length: None,
        timing: Some(ProbeTiming {
            pacing_mode: ProbePacing::Lockstep,
            applied_from_us: edge.ceiling,
            applied_until_us: edge.ceiling,
            lateness_us,
            error_mm: travel,
            error_budget_mm: travel,
            applied_at_us: None,
            first_read_at_us: None,
        }),
    })
}

/// Geometry whose switch-direction displacement is bounded by the firmware's announced feed.
enum MotionBasis {
    Direct,
    CoreXy,
    VerticalDelta,
}

impl MotionBasis {
    fn for_board(machine: &Machine, track: &BoardTrack) -> Option<Self> {
        if !machine.state().pose_valid
            || track.boot_compatible == Some(false)
            || !track.declarations_compatible
        {
            return None;
        }
        let motion = track.homing_cycle?.motion;
        match &machine.definition().kinematics {
            KinematicsDefinition::Cartesian | KinematicsDefinition::FiveAxis(_) => Some(Self::Direct),
            // These forecasts depend on the firmware using the same controller solution as the model.
            KinematicsDefinition::LinearMatrix(matrix)
                if track.boot_compatible == Some(true)
                    && matrix
                        .matrix_actuator_from_joint
                        .iter()
                        .map(Vec::as_slice)
                        .eq(COREXY_MATRIX.iter().map(AsRef::<[_]>::as_ref))
                    && matrix.inputs.iter().map(|id| id.0).eq([0, 1, 2])
                    && matrix.outputs.iter().map(bench_types::JointId::as_str).eq(["x", "y", "z"])
                    && motion.axes.is_power_of_two() =>
            {
                Some(Self::CoreXy)
            }
            KinematicsDefinition::Delta(_)
                if track.boot_compatible == Some(true) && motion.axes == 1 << 2 =>
            {
                Some(Self::VerticalDelta)
            }
            _ => None,
        }
    }

    /// The monitored coordinate and a reserve for rounding to discrete motor steps.
    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    fn endstop_position(
        &self,
        machine: &Machine,
        track: &BoardTrack,
        endstop: &EndstopDefinition,
        axis: usize,
    ) -> Option<(f64, f64)> {
        let state = machine.state();
        let drives = machine.definition().actuators.iter().zip(&state.actuators);
        let step_size = |(binding, actuator): (
            &bench_config::definition::ActuatorBinding,
            &bench_machine::state::ActuatorState,
        )| {
            (actuator.board == track.board
                && binding.gear_ratio == 1.0
                && binding.direction_sign == 1
                && actuator.steps_per_unit.is_finite()
                && actuator.steps_per_unit > 0.0)
                .then(|| 1.0 / actuator.steps_per_unit)
        };
        match (self, endstop.position_basis) {
            (Self::Direct | Self::CoreXy, EndstopBasis::Axis)
                if matches!(self, Self::Direct) || endstop.axis.0 == 'z' =>
            {
                let mut matching = drives.filter(|(binding, actuator)| {
                    actuator.board == track.board
                        && matches!(binding.role, ActuatorRole::Motion { axis } if axis == endstop.axis)
                });
                let step = step_size(matching.next()?)?;
                matching.next().is_none().then_some((state.axis_positions[axis], step))
            }
            (Self::CoreXy, EndstopBasis::Axis) if matches!(endstop.axis.0, 'x' | 'y') => {
                let motor = |slot| {
                    drives.clone().find(|(binding, actuator)| {
                    actuator.board == track.board && binding.actuator.0 == slot
                        && matches!(binding.role, ActuatorRole::Coupled { solver_input } if solver_input == slot)
                })
                };
                // A joint is half a belt sum or difference. Reserve one step per motor at each endpoint.
                let reserve = step_size(motor(0)?)? + step_size(motor(1)?)?;
                Some((state.axis_positions[axis], reserve))
            }
            (Self::VerticalDelta, EndstopBasis::Actuator) => {
                let motor = endstop.actuator?;
                let slot = "xyz".find(endstop.axis.0)? as u8;
                let tower = drives.clone().find(|(binding, actuator)| {
                    actuator.board == track.board && binding.actuator == motor && motor.0 == slot
                        && matches!(binding.role, ActuatorRole::Coupled { solver_input } if solver_input == slot)
                })?;
                // At fixed XY every linear-delta tower moves one unit for each unit of Z travel.
                Some((tower.1.position, step_size(tower)?))
            }
            _ => None,
        }
    }
}

pub(super) fn grant_window(machine: &Machine, track: &BoardTrack, nominal: u64) -> u64 {
    let Some(cycle) = track.homing_cycle else { return nominal };
    let Some(basis) = MotionBasis::for_board(machine, track) else { return nominal.min(WINDOW_US) };
    let motion = cycle.motion;
    let definition = machine.definition();
    let state = machine.state();
    let feed = f64::from(motion.feed_milli_units_s) / 1000.0;
    if feed <= 0.0 {
        return nominal.min(WINDOW_US);
    }
    let mut window = nominal;
    for (endstop, switch) in definition.endstops.iter().zip(&state.endstops) {
        let Some(input) = state.inputs.iter().find(|input| input.input_id == endstop.input) else { continue };
        if input.board != track.board || input.authority != InputAuthority::Model || input.pin.is_none() {
            continue;
        }
        let Some(axis) = definition.axes.iter().position(|axis| axis.axis_id == endstop.axis) else {
            continue;
        };
        let Some((position, reserve)) = basis.endstop_position(machine, track, endstop, axis) else {
            return nominal.min(WINDOW_US);
        };
        let distance = (position - transition_value(endstop, !switch.triggered)).abs();
        if !matches!(basis, MotionBasis::VerticalDelta) && !motion.includes_axis(endstop.axis.0) {
            if matches!(basis, MotionBasis::CoreXy)
                && matches!(endstop.axis.0, 'x' | 'y')
                && (motion.includes_axis('x') || motion.includes_axis('y'))
            {
                // The unselected joint can drift at half the selected feed if one motor stops first.
                window = window.min(clearance_window(distance, reserve, feed / 2.0));
            }
            continue;
        }
        let home_axis = if matches!(basis, MotionBasis::VerticalDelta) {
            let Some(axis) = definition.axes.iter().find(|axis| axis.axis_id.0 == 'z') else {
                return nominal.min(WINDOW_US);
            };
            axis
        } else {
            &definition.axes[axis]
        };
        let toward_min = match home_axis.home_direction {
            HomeDirection::Min => !motion.backing_off,
            HomeDirection::Max => motion.backing_off,
            HomeDirection::None => return nominal.min(WINDOW_US),
        };
        let moving_toward_switch = toward_min == (endstop.end == AxisEnd::Min);
        if moving_toward_switch == switch.triggered {
            // Even a motor moving away from a threshold can cross it within quantization error.
            if matches!(basis, MotionBasis::CoreXy) && distance <= reserve {
                window = window.min(WINDOW_US);
            }
            continue;
        }
        window = window.min(clearance_window(distance, reserve, feed));
    }
    window
}

fn clearance_window(distance: f64, reserve: f64, rate: f64) -> u64 {
    let remaining = (distance - reserve).max(0.0);
    let safe_window = (remaining * 1_000_000.0 / rate).floor() as u64;
    safe_window.max(WINDOW_US)
}
