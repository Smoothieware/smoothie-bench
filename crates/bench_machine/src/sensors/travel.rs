//! Travel checks (spec 03 3.13): motion beyond an axis's limits while it is homed yields
//! `machine.out_of_travel` once per excursion (re-armed when the axis is back inside); motion while unhomed with
//! a tool process active (spindle on, laser firing, filament feeding) yields `machine.unhomed_motion` once per
//! axis until it is homed. Unhomed motion without a tool process is normal (homing itself is such motion).
//!
//! An axis resting on its own triggered endstop is at its mechanical end: the firmware stops a homing approach
//! only after it reads the pin, so the carriage settles slightly beyond the trigger position. An excursion past a
//! limit by no more than that endstop's hysteresis plus `ENDSTOP_REACTION_ALLOWANCE`, while the endstop at that
//! end is triggered, is therefore not out of travel (spec 03 3.13).
use crate::machine::Machine;
use crate::state::PeripheralData;
use bench_config::definition::AxisEnd;
use bench_types::warning::{self, WarningContext, WarningSeverity};
use bench_types::Warning;

/// Positions within this distance of a limit count as inside, mm or degrees.
pub const TRAVEL_TOLERANCE: f64 = 1e-6;

/// How far a homing approach can run past a triggered endstop before the firmware reacts, mm or degrees: its
/// 10 ms endstop poll at its default `slow_rate` of 10 mm/s.
pub const ENDSTOP_REACTION_ALLOWANCE: f64 = 0.1;

impl Machine {
    /// Checks every axis after a pose update, then remembers the axis values.
    pub(crate) fn check_travel(&mut self) {
        let tool_active = self.state.peripherals.iter().any(|p| match p.data {
            PeripheralData::Spindle { on, .. } => on,
            PeripheralData::Laser { firing, .. } => firing,
            PeripheralData::Extruder { flow_mm3_per_s, .. } => flow_mm3_per_s > 0.0,
            _ => false,
        });
        for axis in 0..self.def.axes.len() {
            let value = self.state.axis_positions[axis];
            let moved = (value - self.sensors.axis_values[axis]).abs() > f64::MIN_POSITIVE;
            let definition = &self.def.axes[axis];
            let below = definition.min - TRAVEL_TOLERANCE - value;
            let above = value - definition.max - TRAVEL_TOLERANCE;
            let outside = (below > 0.0 && !self.resting_on_endstop(axis, AxisEnd::Min, below))
                || (above > 0.0 && !self.resting_on_endstop(axis, AxisEnd::Max, above));
            if self.state.homed[axis] {
                self.sensors.unhomed_warned[axis] = false;
                if outside && !self.sensors.out_of_travel[axis] {
                    self.sensors.out_of_travel[axis] = true;
                    let name = definition.axis_id.0.to_string();
                    let message = format!(
                        "axis {name} is at {value:.4}, outside its travel {:.4}..{:.4}",
                        definition.min, definition.max
                    );
                    self.warn_axis(warning::MACHINE_OUT_OF_TRAVEL, name, message);
                } else if !outside {
                    self.sensors.out_of_travel[axis] = false;
                }
            } else if moved && tool_active && !self.sensors.unhomed_warned[axis] {
                self.sensors.unhomed_warned[axis] = true;
                let name = definition.axis_id.0.to_string();
                let message = format!("axis {name} moves with a tool process active while it is not homed");
                self.warn_axis(warning::MACHINE_UNHOMED_MOTION, name, message);
            }
            self.sensors.axis_values[axis] = value;
        }
    }

    fn warn_axis(&mut self, code: &str, axis: String, message: String) {
        let context = WarningContext {
            axis_id: Some(axis.clone()),
            tool_id: self.state.active_tool.as_ref().map(|tool| tool.as_str().to_owned()),
            position_mm: self.state.pose_valid.then(|| self.state.tool_pose.translation.to_array()),
            ..WarningContext::default()
        };
        let warning = Warning {
            code: code.to_owned(),
            severity: WarningSeverity::Caution,
            subject: Some(axis),
            message,
        };
        self.log_warning(&warning);
        self.out.push(crate::machine::MachineOutput::WarningOccurrence(warning, context));
    }

    /// Whether `axis` is pressed against a triggered endstop at `end` and lies beyond its limit by no more than
    /// that endstop's hysteresis plus the firmware's reaction allowance (`excursion` is the distance beyond the
    /// limit).
    fn resting_on_endstop(&self, axis: usize, end: AxisEnd, excursion: f64) -> bool {
        let axis_id = &self.def.axes[axis].axis_id;
        self.def.endstops.iter().enumerate().any(|(index, endstop)| {
            endstop.axis == *axis_id
                && endstop.end == end
                && self.state.endstops[index].triggered
                && excursion <= endstop.hysteresis.max(0.0) + self.sensors.endstop_reaction[index]
        })
    }
}
