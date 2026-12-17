//! Constrain each pulse before pose sampling. Counters belong to the controller. Moving the
//! actuator origin accounts for lost motion without falsifying the next full-state comparison.
use crate::machine::Machine;
use crate::tree::JointDrive;
use bench_config::definition::{AxisEnd, EndstopBasis, InputKind, KinematicsDefinition};
use bench_types::{warning, WarningSeverity};

impl Machine {
    pub(crate) fn constrain_pulse(&mut self, index: usize, before: f64) {
        let Some(slot) = self.solver_slot[index] else { return };
        self.sensors.pressed.resize(self.state.actuators.len(), 0.0);
        self.sensors.impact_reported.resize(self.state.actuators.len(), false);
        let motor = &self.state.actuators[index];
        let pulse = (motor.position - before).abs();
        let mut hit = None;
        let mut positive = motor.position > before;
        let mut proposed = motor.position;
        // A delta's upper tower stops are independent. Hitting one must still let the
        // other carriages move and change the angle of the arms.
        for stop in &self.def.endstops {
            if stop.position_basis != EndstopBasis::Actuator || stop.actuator != Some(motor.actuator) {
                continue;
            }
            let limit = stop.trigger_position;
            if match stop.end {
                AxisEnd::Max => proposed > limit && proposed > before,
                AxisEnd::Min => proposed < limit && proposed < before,
            } {
                proposed = limit;
                hit = Some(stop.axis.0);
            }
        }
        // The builder also knows the bottom of each rail and angular stops on rotary arms.
        if !self.solver.is_linear() {
            for joint in self.tree.joints() {
                let (JointDrive::DeltaCarriage(i) | JointDrive::RotaryDeltaArm(i)) = joint.driven_by else {
                    continue;
                };
                if i != slot || joint.scale == 0.0 {
                    continue;
                }
                let Some((lo, hi)) = joint.limits else { continue };
                let value = joint.value_from(proposed);
                if value < lo || value > hi {
                    proposed = (value.max(lo).min(hi) - joint.offset) / joint.scale;
                    hit = "xyz".chars().nth(slot);
                }
            }
        }
        for (binding, input) in self.solver_slot.iter().enumerate() {
            if let Some(input) = input {
                self.inputs_buf[*input] = self.state.actuators[binding].position;
            }
        }
        self.inputs_buf[slot] = proposed;
        let valid = self.solver.forward(&self.inputs_buf, &mut self.outputs_buf).is_ok();
        let mut reject = !valid;
        if valid {
            for (axis, output) in self.def.axes.iter().zip(&self.axis_output) {
                let Some(output) = output else { continue };
                if axis.rotary_wraps {
                    continue;
                }
                let value = self.outputs_buf[*output];
                let bounded = value.clamp(axis.min, axis.max);
                if (bounded - value).abs() > 1e-8 {
                    hit = Some(axis.axis_id.0);
                    positive = value > bounded;
                    self.outputs_buf[*output] = bounded;
                    reject |= !self.solver.is_linear();
                }
            }
            if let KinematicsDefinition::Delta(delta) = &self.def.kinematics {
                reject |= self.outputs_buf[0].hypot(self.outputs_buf[1]) > delta.print_radius + 1e-8;
            }
        }
        if !reject && hit.is_none() {
            self.sensors.pressed[index] = 0.0;
            self.sensors.impact_reported[index] = false;
            return;
        }
        // Project linear couplings back to both belts to preserve tangential travel.
        // For a nonlinear mechanism discard only the offending motor pulse.
        if reject {
            self.place_motor(index, before);
        } else if self.solver.is_linear() {
            if self.solver.inverse(&self.outputs_buf, &mut self.inputs_buf).is_err() {
                self.place_motor(index, before);
            } else {
                for binding in 0..self.solver_slot.len() {
                    if let Some(input) = self.solver_slot[binding] {
                        self.place_motor(binding, self.inputs_buf[input]);
                    }
                }
            }
        } else {
            self.place_motor(index, proposed);
        }
        self.sensors.pressed[index] += pulse;
        self.frame_contact(index, hit, pulse, positive);
    }

    fn place_motor(&mut self, index: usize, position: f64) {
        let motor = &mut self.state.actuators[index];
        motor.base_position += position - motor.position;
        motor.position = position;
    }

    fn frame_contact(&mut self, index: usize, axis: Option<char>, pulse: f64, mut positive: bool) {
        let motor = &self.state.actuators[index];
        let distance = self.sensors.pressed[index];
        for (i, stop) in self.def.endstops.iter().enumerate() {
            if Some(stop.axis.0) != axis {
                continue;
            }
            let toward = motor.last_direction_forward == (self.def.actuators[index].direction_sign > 0);
            if (stop.position_basis == EndstopBasis::Actuator
                || matches!(self.def.kinematics, KinematicsDefinition::Cartesian))
                && (stop.end == AxisEnd::Max) != toward
            {
                continue;
            }
            let announced = self.sensors.active_homing.as_ref().filter(|h| {
                h.board == motor.board && !h.motion.backing_off && h.motion.includes_axis(stop.axis.0)
            });
            let allowance = if let Some(h) = announced {
                let seconds = (f64::from(h.debounce_polls) + 1.0) * 0.010 + 0.0001;
                f64::from(h.motion.feed_milli_units_s) * seconds / 1000.0
            } else if self.state.endstops[i].triggered
                && self
                    .def
                    .axes
                    .iter()
                    .position(|a| a.axis_id == stop.axis)
                    .is_some_and(|axis| self.sensors.homing.following(axis))
            {
                self.sensors.endstop_reaction[i]
            } else {
                continue;
            };
            if distance <= stop.hysteresis + allowance + pulse {
                return;
            }
        }
        let alarm = self.def.inputs.iter().enumerate().position(|(i, input)| {
            self.state.inputs[i].board == motor.board
                && matches!(&input.kind, InputKind::ServoAlarm { actuators } if actuators.contains(&motor.actuator.0))
        });
        let now = self.state.time;
        // Prefer the actual tower over virtual XYZ outputs on parallel mechanisms.
        let slot = self.solver_slot[index];
        let joints = self.tree.joints();
        let logical = self.def.axes.iter().position(|a| Some(a.axis_id.0) == axis);
        let joint = joints.iter().position(|j| matches!(j.driven_by,
            JointDrive::DeltaCarriage(i) | JointDrive::RotaryDeltaArm(i) if Some(i) == slot
        )).or_else(|| joints.iter().position(|j| match j.driven_by {
            JointDrive::Axis(i) => Some(i) == logical,
            JointDrive::SolverOutput(i) => Some(i) == logical.and_then(|a| self.axis_output[a]),
            _ => false,
        }));
        if let Some(i) = joint {
            if matches!(joints[i].driven_by, JointDrive::DeltaCarriage(_) | JointDrive::RotaryDeltaArm(_)) {
                positive = motor.last_direction_forward == (self.def.actuators[index].direction_sign > 0);
            }
            positive ^= joints[i].scale < 0.0;
        }
        self.state.frame_impact = Some(crate::state::FrameImpact {
            time: now, joint, positive, servo: alarm.is_some(),
        });
        let fresh = !std::mem::replace(&mut self.sensors.impact_reported[index], true);
        if let Some(i) = alarm {
            if !self.state.inputs[i].active {
                self.drive_input(i, true, now);
            } else if !fresh {
                return;
            }
        } else if !fresh {
            return;
        }
        let reason = if alarm.is_some() {
            "Servo following error. Restart the board and home the machine."
        } else {
            "Stepper lost motion. Home the machine to restore alignment."
        };
        self.warn(
            warning::MACHINE_OUT_OF_TRAVEL,
            WarningSeverity::Caution,
            axis.map(|id| id.to_string()),
            format!("Frame impact. {reason}"),
        );
    }
}
