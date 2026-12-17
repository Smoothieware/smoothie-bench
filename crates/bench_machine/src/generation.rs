//! Firmware generations and declarations (plan 03 step 3.7): a new generation restarts firmware positions at zero
//! while keeping the physical position (spec 03 3.2.3), forgets homing and writes every input of the board
//! (step 3.10: the initial overrides precede the first `Pace` grant); declarations rebind pins and set the
//! actuators' steps per unit.
use crate::bindings::PinBindingTable;
use crate::declarations::{DeclarationChange, Declarations};
use crate::machine::Machine;
use crate::state::Trust;
use bench_ingest::event::Generation;
use bench_types::warning::{self, WarningSeverity};
use bench_types::{LogEvent, SimTime};

impl Machine {
    /// New firmware generation: steps restart at zero from the current physical position.
    pub(crate) fn begin_generation(&mut self, b: usize, generation: Generation, time: SimTime) {
        let board = self.state.boards[b].board.clone();
        for a in self.state.actuators.iter_mut().filter(|a| a.board == board) {
            a.base_position = a.position;
            a.steps = 0;
            a.step_total_forward = 0;
            a.step_total_backward = 0;
            a.firmware_step_offset = 0;
        }
        for input in self.state.inputs.iter_mut().filter(|input| input.board == board) {
            input.firmware_read = None;
        }
        self.state.frame_impact = None;
        // Each generation starts with step bounds; its first whole move (a fast board) switches them.
        self.segmenter.set_options(self.options.segmentation.clone());
        for (def, input) in self.def.inputs.iter().zip(&mut self.state.inputs) {
            if input.board == board
                && matches!(def.kind, bench_config::definition::InputKind::ServoAlarm { .. })
            {
                input.active = false;
            }
        }
        let runtime = &mut self.state.boards[b];
        let previous = runtime.generation.replace(generation);
        runtime.trust = Trust::Ok;
        runtime.dropped = 0;
        runtime.steps_since_check = 0;
        runtime.unbound_pins.clear();
        runtime.inputs_checked = false;
        self.declarations[b] = Declarations::default();
        self.rebind();
        for homed in &mut self.state.homed {
            *homed = false;
        }
        for axis in 0..self.state.axis_positions.len() {
            self.state.firmware_offset[axis] = self.state.axis_positions[axis];
            self.state.homing_shift[axis] = 0.0;
        }
        self.last_mismatch_warning[b] = None;
        self.sensors.homing.reset();
        self.sensors.pressed.fill(0.0);
        self.sensors.impact_reported.fill(false);
        self.sensors.active_homing = None;
        self.sensors.endstop_reaction.fill(crate::sensors::travel::ENDSTOP_REACTION_ALLOWANCE);
        self.sensors.unhomed_warned.fill(false);
        self.sensors.out_of_travel.fill(false);
        self.settle_endstops();
        self.write_all_inputs(&board, time);
        self.logger.log(LogEvent::Decision {
            topic: "machine.generation".into(),
            chosen: format!("{} generation {generation}", board.as_str()),
            because: format!(
                "new firmware generation (previous {previous:?}): firmware positions restart at zero, physical position kept"
            ),
        });
    }

    pub(crate) fn declaration_changed(&mut self, b: usize, change: DeclarationChange) {
        match change {
            DeclarationChange::Reset => {
                self.rebind();
                self.apply_declared_scales(b);
            }
            DeclarationChange::Actuator(_) => self.apply_declared_scales(b),
            DeclarationChange::Binding => self.rebind(),
        }
    }

    /// Uses the declared steps per unit of `b`'s actuators; warns when the definition's design value differs.
    pub(crate) fn apply_declared_scales(&mut self, b: usize) {
        let board = self.state.boards[b].board.clone();
        for index in 0..self.state.actuators.len() {
            if self.state.actuators[index].board != board {
                continue;
            }
            let actuator = self.state.actuators[index].actuator;
            let declared = self.declarations[b].actuator(actuator).map(|d| d.steps_per_mm);
            let design = self.def.actuators[index].steps_per_unit;
            let (value, from_declaration) = match declared {
                Some(v) => (v, true),
                None => (design.unwrap_or(0.0), false),
            };
            let a = &self.state.actuators[index];
            if (a.steps_per_unit - value).abs() <= 1e-12 * value.abs()
                && a.steps_per_unit_declared == from_declaration
            {
                continue;
            }
            self.state.actuators[index].steps_per_unit = value;
            self.state.actuators[index].steps_per_unit_declared = from_declaration;
            self.update_position(index);
            self.pose_dirty = true;
            if let (Some(declared), Some(design)) = (declared, design) {
                if differs_from_design(declared, design) {
                    let message = format!(
                        "{} actuator {} steps with {declared} steps per unit; the definition says {design}; the declared value is used",
                        board.as_str(),
                        actuator.0
                    );
                    self.warn(
                        warning::MACHINE_STEPS_PER_UNIT_MISMATCH,
                        WarningSeverity::Caution,
                        Some(board.as_str().to_owned()),
                        message,
                    );
                }
            }
        }
    }

    pub(crate) fn rebind(&mut self) {
        let declared: Vec<(u8, &Declarations)> =
            self.state.boards.iter().zip(&self.declarations).map(|(r, d)| (r.board.index(), d)).collect();
        self.bindings = PinBindingTable::build(&self.def, &self.default_board, &declared);
    }
}

/// Whether a declared scale is another scale than the designed one. The firmware declares steps per unit to
/// four decimals, so 32000 steps per turn (88.888889 per degree) arrives as 88.8889: the same scale.
fn differs_from_design(declared: f64, design: f64) -> bool {
    (declared - design).abs() > 5.0e-5 + 1e-9 * design.abs()
}

#[cfg(test)]
mod scale_tests {
    #[test]
    fn a_four_decimal_declaration_is_the_designed_scale_and_a_real_difference_is_not() {
        assert!(!super::differs_from_design(88.8889, 32000.0 / 360.0));
        assert!(!super::differs_from_design(80.0, 80.0));
        assert!(super::differs_from_design(88.889, 32000.0 / 360.0));
        assert!(super::differs_from_design(80.01, 80.0));
    }
}
