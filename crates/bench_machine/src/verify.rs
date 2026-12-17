//! Position verification against full-state keyframes (spec 03 3.13, plan 03 step 3.7).
//!
//! The firmware's step position of an actuator is expected to equal the bench's steps plus the firmware step
//! offset. A difference while no step happened since the previous check is a position jump (homing or a position
//! reset): the offset absorbs it, the machine does not move, and the axes whose firmware offset changed become
//! homed (`machine.homing_detected`). The same holds after motion while the homing tracker has seen a home
//! endstop trigger (`sensors::homing`): the firmware resets its position after the back-off steps. Any other
//! difference after motion is a mismatch: the bench warns
//! (`machine.kinematics_mismatch`, rate-limited per board, silent after a known loss) and adopts the firmware's
//! counts so that the model follows the firmware.
use crate::machine::Machine;
use crate::solver::common::steps_to_units;
use crate::state::{ActuatorState, SnapshotCheck, SnapshotOutcome, Trust};
use bench_ingest::event::BoardFullState;
use bench_types::warning::{self, WarningSeverity};
use bench_types::SimTime;

impl Machine {
    pub(crate) fn verify(&mut self, b: usize, full: &BoardFullState, time: SimTime) {
        let board = self.state.boards[b].board.clone();
        let trusted = self.state.boards[b].trust == Trust::Ok;
        let quiet = trusted && (self.state.boards[b].steps_since_check == 0 || self.homing_engaged());
        let degraded = self.state.boards[b].trust == Trust::Degraded;
        let tolerance = i64::from(self.options.tolerance_steps);
        let mut position_jump = false;
        let mut positions_match = true;
        let mut totals_match = true;
        // (binding index, firmware steps in bench terms) of actuators whose counts are adopted.
        let mut adopt: Vec<(usize, i64)> = Vec::new();
        let mut firmware_steps: Vec<i64> = self.state.actuators.iter().map(|a| a.steps).collect();
        for totals in &full.actuators {
            let Some(index) = self.binding_index(b, totals.actuator) else { continue };
            let a = &mut self.state.actuators[index];
            let expected = a.steps + a.firmware_step_offset;
            if (totals.position - expected).abs() > tolerance {
                positions_match = false;
                if quiet {
                    position_jump = true;
                    a.firmware_step_offset = totals.position - a.steps;
                } else {
                    adopt.push((index, totals.position - a.firmware_step_offset));
                }
            }
            firmware_steps[index] = totals.position - a.firmware_step_offset;
            if totals.up != a.step_total_forward || totals.down != a.step_total_backward {
                totals_match = false;
                a.step_total_forward = totals.up;
                a.step_total_backward = totals.down;
            }
        }
        let max_axis_error = self.max_axis_error(&firmware_steps);
        let adopted = !adopt.is_empty() || !totals_match;
        for (index, steps) in &adopt {
            let before = self.state.actuators[*index].position;
            self.state.actuators[*index].steps = *steps;
            self.update_position(*index);
            self.constrain_pulse(*index, before);
        }
        if !adopt.is_empty() && !degraded {
            self.mismatch_warning(b, time, max_axis_error, adopt.len());
        }
        let runtime = &mut self.state.boards[b];
        runtime.steps_since_check = 0;
        runtime.trust = Trust::Ok;
        self.refresh_pose();
        self.update_offsets(position_jump, &board);
        self.state.last_snapshot_check = Some(SnapshotCheck {
            time,
            board,
            max_axis_error,
            positions_match,
            totals_match,
            outcome: if adopted {
                SnapshotOutcome::Adopted
            } else if position_jump {
                SnapshotOutcome::PositionJump
            } else {
                SnapshotOutcome::Matched
            },
        });
    }

    /// Largest axis difference between the firmware's step positions and the bench's, in axis units.
    fn max_axis_error(&mut self, firmware_steps: &[i64]) -> f64 {
        let physical = |_: usize, a: &ActuatorState| a.base_position;
        let Some(firmware) = self.axes_of(&physical, &|i, _| firmware_steps[i]) else { return f64::INFINITY };
        let Some(bench) = self.axes_of(&physical, &|_, a| a.steps) else { return f64::INFINITY };
        firmware.iter().zip(&bench).map(|(f, b)| (f - b).abs()).fold(0.0, f64::max)
    }

    /// Axis values for a start position and a step count chosen per actuator, or `None` when the solver rejects
    /// them.
    fn axes_of(
        &mut self,
        start: &dyn Fn(usize, &ActuatorState) -> f64,
        steps: &dyn Fn(usize, &ActuatorState) -> i64,
    ) -> Option<Vec<f64>> {
        for (index, slot) in self.solver_slot.iter().enumerate() {
            if let Some(slot) = slot {
                let a = &self.state.actuators[index];
                let binding = &self.def.actuators[index];
                self.inputs_buf[*slot] = start(index, a)
                    + steps_to_units(
                        steps(index, a),
                        a.steps_per_unit,
                        f64::from(binding.direction_sign),
                        binding.gear_ratio,
                    );
            }
        }
        self.solver.forward(&self.inputs_buf, &mut self.outputs_buf).ok()?;
        Some(self.axis_output.iter().map(|o| o.map_or(0.0, |o| self.outputs_buf[o])).collect())
    }

    /// Recomputes the firmware offsets (physical axis minus firmware axis); after a position jump, axes whose
    /// offset moved by more than the homing threshold become homed.
    fn update_offsets(&mut self, position_jump: bool, board: &bench_types::BoardId) {
        let origin = self.firmware_origin.clone();
        let Some(firmware) = self.axes_of(&|i, _| origin[i], &|_, a| a.steps + a.firmware_step_offset) else {
            return;
        };
        let mut homed_axes = Vec::new();
        for (axis, fw) in firmware.iter().enumerate() {
            if self.axis_output[axis].is_none() {
                continue;
            }
            let offset = self.state.axis_positions[axis] - fw;
            if position_jump
                && (offset - self.state.firmware_offset[axis]).abs() > self.options.homing_threshold
            {
                self.state.homed[axis] = true;
                self.state.homing_shift[axis] = 0.0;
                self.sensors.homing.stop_following();
                homed_axes.push(self.def.axes[axis].axis_id.0.to_string());
                self.homing_done(axis);
            }
            self.state.firmware_offset[axis] = offset;
        }
        if !homed_axes.is_empty() {
            let message = format!(
                "{}: the firmware position jumped (homing or position reset); axes {} are homed",
                board.as_str(),
                homed_axes.join(", ")
            );
            self.warn(
                warning::MACHINE_HOMING_DETECTED,
                WarningSeverity::Info,
                Some(board.as_str().to_owned()),
                message,
            );
        }
    }

    fn mismatch_warning(&mut self, b: usize, time: SimTime, error: f64, actuators: usize) {
        let interval = self.options.mismatch_warning_interval_us;
        if let Some(last) = self.last_mismatch_warning[b] {
            if time.saturating_since(last).0 < interval {
                return;
            }
        }
        self.last_mismatch_warning[b] = Some(time);
        let board = self.state.boards[b].board.as_str().to_owned();
        let message = format!(
            "{board}: the firmware's step counts differ from the bench's on {actuators} actuator(s) (largest axis error {error:.6}); the firmware's counts are adopted"
        );
        self.warn(warning::MACHINE_KINEMATICS_MISMATCH, WarningSeverity::Caution, Some(board), message);
    }
}
