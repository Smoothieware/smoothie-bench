//! Virtual endstops (spec 03 3.12): an endstop triggers when its axis (or actuator) value is at or beyond its
//! trigger position and releases once the value is back by more than its hysteresis. Values are evaluated after
//! every pose update; the transition time is interpolated linearly between the previous and the current
//! evaluation, rounded up to the next microsecond, and the input's switch latency is added. The firmware only
//! stops a homing move once it reads the endstop pin active, so this is what makes `G28` work.
use crate::machine::Machine;
use bench_config::definition::{AxisEnd, EndstopBasis, EndstopDefinition};
use bench_types::{SimDuration, SimTime};

/// Whether an endstop is triggered at `value`, given whether it was triggered before (hysteresis on release).
#[must_use]
pub fn endstop_triggered(endstop: &EndstopDefinition, value: f64, was_triggered: bool) -> bool {
    let margin = if was_triggered { endstop.hysteresis.max(0.0) } else { 0.0 };
    match endstop.end {
        AxisEnd::Min => value <= endstop.trigger_position + margin,
        AxisEnd::Max => value >= endstop.trigger_position - margin,
    }
}

/// The value at which an endstop changes to `triggered`.
#[must_use]
pub fn transition_value(endstop: &EndstopDefinition, triggered: bool) -> f64 {
    let margin = if triggered { 0.0 } else { endstop.hysteresis.max(0.0) };
    match endstop.end {
        AxisEnd::Min => endstop.trigger_position + margin,
        AxisEnd::Max => endstop.trigger_position - margin,
    }
}

/// When a straight move from `v0` at `t0` to `v1` at `t1` reaches `level`, rounded up to the next microsecond
/// and clamped to `[t0, t1]`.
pub fn crossing_time(t0: SimTime, v0: f64, t1: SimTime, v1: f64, level: f64) -> SimTime {
    let dv = v1 - v0;
    if t1 <= t0 || dv.abs() <= f64::MIN_POSITIVE {
        return t1.max(t0);
    }
    let u = ((level - v0) / dv).clamp(0.0, 1.0);
    #[allow(clippy::cast_precision_loss)]
    let at = t0.0 as f64 + (t1.0 - t0.0) as f64 * u;
    // A tiny tolerance keeps exact microseconds exact despite rounding in the division.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rounded = (at - 1e-6).ceil().max(0.0) as u64;
    SimTime(rounded.clamp(t0.0, t1.0))
}

impl Machine {
    /// Marks a homing ceiling through which all pulses have been applied. The next crossing cannot be
    /// interpolated back across a stationary interval preceding this confirmation.
    pub fn confirm_endstop_pose(&mut self, time: SimTime) {
        if self.state.pose_valid && !self.pose_dirty {
            self.sensors.evaluated_at = self.sensors.evaluated_at.max(time);
        }
    }

    /// The value an endstop watches: its axis, or its actuator for `EndstopBasis::Actuator`.
    fn endstop_value(&self, index: usize) -> Option<f64> {
        let endstop = &self.def.endstops[index];
        match endstop.position_basis {
            EndstopBasis::Axis => {
                let axis = self.def.axes.iter().position(|a| a.axis_id == endstop.axis)?;
                Some(self.state.axis_positions[axis])
            }
            EndstopBasis::Actuator => {
                let actuator = endstop.actuator?;
                self.state.actuators.iter().find(|a| a.actuator == actuator).map(|a| a.position)
            }
        }
    }

    /// Evaluates every endstop after a pose update at `now`; transitions drive their inputs and the homing
    /// tracker.
    pub(crate) fn update_endstops(&mut self, now: SimTime) {
        let from = self.sensors.evaluated_at;
        for index in 0..self.def.endstops.len() {
            let Some(value) = self.endstop_value(index) else { continue };
            let previous = self.sensors.endstop_values[index].replace(value).unwrap_or(value);
            let endstop = &self.def.endstops[index];
            let was = self.state.endstops[index].triggered;
            let triggered = endstop_triggered(endstop, value, was);
            if triggered == was {
                continue;
            }
            let crossed = crossing_time(from, previous, now, value, transition_value(endstop, triggered));
            let input = self.def.inputs.iter().position(|i| i.input_id == endstop.input);
            self.state.endstops[index].triggered = triggered;
            self.sensors.endstop_reaction[index] = input
                .filter(|_| triggered)
                .and_then(|input| self.homing_reaction(index, input))
                .unwrap_or(super::travel::ENDSTOP_REACTION_ALLOWANCE);
            self.homing_endstop(index, triggered);
            if let Some(input) = input {
                let at = crossed.plus(SimDuration(u64::from(self.def.inputs[input].latency_us())));
                self.drive_input(input, triggered, at);
            }
        }
        self.sensors.evaluated_at = now;
    }

    fn homing_reaction(&self, endstop: usize, input: usize) -> Option<f64> {
        let active = self.sensors.active_homing.as_ref()?;
        let motion = active.motion;
        let switch = &self.def.endstops[endstop];
        let input_state = &self.state.inputs[input];
        if motion.backing_off
            || active.debounce_polls == 0
            || !motion.includes_axis(switch.axis.0)
            || active.board != input_state.board
            || input_state.authority != crate::state::InputAuthority::Model
        {
            return None;
        }
        let feed = f64::from(motion.feed_milli_units_s) / 1000.0;
        let firmware_seconds = (f64::from(active.debounce_polls) + 1.0) * 0.010;
        let application_seconds = (f64::from(self.def.inputs[input].latency_us()) + 50.0) / 1_000_000.0;
        Some(feed * (firmware_seconds + application_seconds))
    }

    /// Sets every endstop's state from the current pose without emitting anything (power-on, reset, start of a
    /// generation: the initial overrides carry the result).
    pub(crate) fn settle_endstops(&mut self) {
        for index in 0..self.def.endstops.len() {
            let Some(value) = self.endstop_value(index) else { continue };
            self.sensors.endstop_values[index] = Some(value);
            let triggered = endstop_triggered(&self.def.endstops[index], value, false);
            self.state.endstops[index].triggered = triggered;
            let input = self.def.inputs.iter().position(|i| i.input_id == self.def.endstops[index].input);
            if let Some(input) = input {
                self.state.inputs[input].active = triggered;
            }
        }
        self.sensors.evaluated_at = self.state.time;
    }
}
