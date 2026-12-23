//! Bench-driven inputs (spec 03 3.7.1, 13.9): the level written with an `InputOverride`, wired-OR of inputs
//! sharing a pin, and the writer used by endstops, the UI toggles of static inputs and later the probes.
use crate::bindings::pin_key;
use crate::machine::{InputOverride, Machine, MachineOutput};
use crate::state::InputAuthority;
use bench_config::definition::{InputDefinition, InputKind};
use bench_ingest::event::PinDirection;
use bench_types::api::{DrivenInput, DrivenInputs, InputSource};
use bench_types::WarningSeverity;
use bench_types::{BoardId, PinIndex, SimTime};
use std::collections::VecDeque;

const INPUT_HISTORY_LIMIT: usize = 128;

/// Recent electrical states captured in the same order as the corresponding firmware writes.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct InputHistory {
    revision: u64,
    changes: VecDeque<Vec<DrivenInput>>,
}

impl InputHistory {
    fn push(&mut self, inputs: Vec<DrivenInput>) {
        if self.changes.len() == INPUT_HISTORY_LIMIT {
            self.changes.pop_front();
        }
        self.revision += 1;
        self.changes.push_back(inputs);
    }

    fn after(&self, revision: u64, limit: usize) -> (u64, Vec<Vec<DrivenInput>>) {
        let oldest_cursor = self.revision - self.changes.len() as u64;
        let dropped = oldest_cursor.saturating_sub(revision);
        let offset = revision.saturating_sub(oldest_cursor);
        let changes = self
            .changes
            .iter()
            .skip(offset.min(INPUT_HISTORY_LIMIT as u64) as usize)
            .take(limit)
            .cloned()
            .collect();
        (dropped, changes)
    }
}

/// Which level an `InputOverride` carries (plan 03 step 3.4 item 4). `Electrical`: the level on the wire
/// (`active_level`, the firmware applies the pin's `!` itself). `Logical`: the level after the configured `!`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverridePolarity {
    /// Electrical level (default).
    #[default]
    Electrical,
    /// Level after the pin's `!` modifier.
    Logical,
}

/// The level to write for an input that is `active` under `polarity`. `Static` inputs carry their level
/// directly (under `Logical` it is still XORed with the pin's `!`).
#[must_use]
pub fn override_level_for(polarity: OverridePolarity, input: &InputDefinition, active: bool) -> bool {
    let electrical = match input.kind {
        InputKind::Static { level } => level,
        _ => active == input.active_level,
    };
    match polarity {
        OverridePolarity::Electrical => electrical,
        OverridePolarity::Logical => {
            let bang = pin_key(&input.pin.pin).is_some_and(|(_, inverted)| inverted);
            electrical != bang
        }
    }
}

/// [`override_level_for`] with the default polarity.
#[must_use]
pub fn override_level(input: &InputDefinition, active: bool) -> bool {
    override_level_for(OverridePolarity::Electrical, input, active)
}

impl Machine {
    /// Revision of the latest input state change within this model instance.
    #[must_use]
    pub fn input_revision(&self) -> u64 {
        self.input_history.revision
    }

    /// The number of evicted changes since the cursor and the first retained states after it.
    #[must_use]
    pub fn input_changes_after(&self, revision: u64, limit: usize) -> (u64, Vec<Vec<DrivenInput>>) {
        self.input_history.after(revision, limit)
    }

    pub(crate) fn record_input_state(&mut self) {
        self.input_history.push(self.driven_inputs().items);
    }

    /// Read the electrical levels and sources for the definition's firmware inputs.
    #[must_use]
    pub fn driven_inputs(&self) -> DrivenInputs {
        let items = self
            .def
            .inputs
            .iter()
            .zip(&self.state.inputs)
            .filter_map(|(definition, state)| {
                let pin = state.pin?.name()?;
                let role = match &definition.kind {
                    InputKind::Endstop { endstop_id } => format!("endstop_{endstop_id}"),
                    InputKind::Probe { .. } => "probe".into(),
                    InputKind::ToolPresent { .. } => "tool_present".into(),
                    InputKind::ToolClamped { .. } => "tool_clamped".into(),
                    InputKind::FilamentRunout { .. } => "filament_runout".into(),
                    InputKind::VacuumPressure { .. } => "vacuum_pressure".into(),
                    InputKind::ServoAlarm { .. } => "servo_alarm".into(),
                    InputKind::DoorClosed => "door_closed".into(),
                    InputKind::Static { .. } => "static".into(),
                    InputKind::MotorSwitch { .. } => "motor_switch".into(),
                    InputKind::SlotOccupied { .. } => "slot_occupied".into(),
                };
                Some(DrivenInput {
                    board_id: state.board.as_str().into(),
                    pin,
                    role,
                    level: (state.authority != InputAuthority::FirmwareIdle).then_some(u8::from(state.level)),
                    source: match state.authority {
                        InputAuthority::Model => InputSource::Model,
                        InputAuthority::User(_) => InputSource::User,
                        InputAuthority::FirmwareIdle => InputSource::Firmware,
                    },
                    since_sim_time_us: state.written_at.unwrap_or_default().0,
                })
            })
            .collect();
        DrivenInputs { items }
    }

    /// Warns, once per generation and when the board first moves (its declarations are complete by then), about
    /// every modelled input whose pin the firmware did not declare as one it reads (plan 10, pin mapping).
    pub(crate) fn check_inputs_read(&mut self, b: usize) {
        self.state.boards[b].inputs_checked = true;
        if self.declarations[b].pins.is_empty() {
            return;
        }
        let board = self.state.boards[b].board.clone();
        let unread: Vec<(String, PinIndex)> = self
            .state
            .inputs
            .iter()
            .filter(|input| input.board == board)
            .filter_map(|input| Some((input.input_id.as_str().to_owned(), input.pin?)))
            .filter(|(_, pin)| {
                !self.declarations[b].pins.iter().any(|d| d.pin == *pin && d.direction == PinDirection::In)
            })
            .collect();
        for (input, pin) in unread {
            let message = format!(
                "the firmware does not read pin {} of {}, which drives input {input}",
                pin.0,
                board.as_str()
            );
            self.warn("INPUT_PIN_NOT_READ", WarningSeverity::Caution, Some(input), message);
        }
    }

    /// Change the authority for an input the model drives and the firmware declares readable.
    /// Returns the writes, or `None` when this board and pin cannot be controlled.
    pub fn set_input_authority(
        &mut self,
        board: &BoardId,
        pin: PinIndex,
        authority: InputAuthority,
    ) -> Option<&[MachineOutput]> {
        let slot = self.board_index(board)?;
        let readable = self.declarations[slot]
            .pins
            .iter()
            .any(|entry| entry.pin == pin && entry.direction == PinDirection::In);
        if !readable {
            return None;
        }
        let first = self.state.inputs.iter().find(|input| &input.board == board && input.pin == Some(pin))?;
        let previous = first.authority;
        self.out.clear();
        self.out.append(&mut self.pending);
        if authority != previous {
            for input in
                self.state.inputs.iter_mut().filter(|input| &input.board == board && input.pin == Some(pin))
            {
                input.authority = authority;
            }
            self.write_pin(board, pin, self.pin_level(board, pin), self.state.time);
        }
        Some(&self.out)
    }

    /// Sets a bench-driven input active or inactive at the current time (UI toggles of static inputs, tool and
    /// door switches). Unknown ids do nothing. The output is valid until the next call.
    pub fn set_input(&mut self, input_id: &str, active: bool) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        if let Some(index) = self.def.inputs.iter().position(|i| i.input_id.as_str() == input_id) {
            let time = self.state.time;
            self.drive_input(index, active, time);
        }
        &self.out
    }

    /// Drives the `FilamentRunout` inputs of an extruder from its spool state (spec 05 5.5.4); `at` is when the
    /// filament crossed the runout point. The output is valid until the next call.
    pub fn set_filament_runout(&mut self, extruder: &str, runout: bool, at: SimTime) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        for index in 0..self.def.inputs.len() {
            let follows = matches!(&self.def.inputs[index].kind,
                InputKind::FilamentRunout { extruder_id } if extruder_id == extruder);
            if follows && self.state.inputs[index].active != runout {
                self.drive_input(index, runout, at);
            }
        }
        &self.out
    }

    /// Records an input's activity and writes its pin's level when it changes (`at` is when the firmware should
    /// see it).
    pub(crate) fn drive_input(&mut self, index: usize, active: bool, at: SimTime) {
        self.state.inputs[index].active = active;
        let board = self.state.inputs[index].board.clone();
        let Some(pin) = self.state.inputs[index].pin else { return };
        let Some(level) = self.pin_level(&board, pin) else { return };
        if level == self.state.inputs[index].level && self.state.inputs[index].written_at.is_some() {
            return;
        }
        self.write_pin(&board, pin, Some(level), at);
    }

    /// Writes the current level of every input pin of `board` (start of a generation, before the first grant).
    pub(crate) fn write_all_inputs(&mut self, board: &BoardId, at: SimTime) {
        let mut pins: Vec<PinIndex> =
            self.state.inputs.iter().filter(|i| &i.board == board).filter_map(|i| i.pin).collect();
        pins.sort_unstable_by_key(|p| p.0);
        pins.dedup();
        for pin in pins {
            let level = self.pin_level(board, pin);
            self.write_pin(board, pin, level, at);
        }
    }

    /// Reasserts the current board input levels after reconnecting to the same running firmware.
    pub fn reassert_inputs(&mut self, board: &BoardId) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        self.write_all_inputs(board, self.state.time);
        &self.out
    }

    /// Wired-OR of the inputs sharing a pin: the active level of the first active input, else the idle level of
    /// the first input.
    fn pin_level(&self, board: &BoardId, pin: PinIndex) -> Option<bool> {
        let polarity = self.options.polarity;
        let sharing = || {
            self.def
                .inputs
                .iter()
                .zip(&self.state.inputs)
                .filter(move |(_, s)| &s.board == board && s.pin == Some(pin))
        };
        match sharing().next()?.1.authority {
            InputAuthority::User(level) => return Some(level),
            InputAuthority::FirmwareIdle => return None,
            InputAuthority::Model => {}
        }
        sharing()
            .find(|(_, s)| s.active)
            .or_else(|| sharing().next())
            .map(|(def, s)| override_level_for(polarity, def, s.active))
    }

    fn write_pin(&mut self, board: &BoardId, pin: PinIndex, level: Option<bool>, at: SimTime) {
        for input in self.state.inputs.iter_mut().filter(|i| &i.board == board && i.pin == Some(pin)) {
            if let Some(level) = level {
                input.level = level;
            }
            input.written_at = Some(at);
        }
        self.record_input_state();
        self.out.push(match level {
            Some(level) => MachineOutput::InputOverride(board.clone(), InputOverride { pin, level, at }),
            None => MachineOutput::InputRelease { board: board.clone(), pin, at },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_history_preserves_same_time_edges_and_reports_exact_eviction() {
        let mut history = InputHistory::default();
        for revision in 1..=130 {
            history.push(vec![DrivenInput {
                board_id: "board0".into(),
                pin: "PA0".into(),
                role: "probe".into(),
                level: Some((revision % 2) as u8),
                source: InputSource::Model,
                since_sim_time_us: 42,
            }]);
        }
        let (dropped, page) = history.after(0, 3);
        assert_eq!(dropped, 2);
        assert_eq!(page.iter().map(|state| state[0].level).collect::<Vec<_>>(), [Some(1), Some(0), Some(1),]);
        assert_eq!(history.after(5, 128).1.len(), 125);
        assert_eq!(history.after(129, 128).1[0][0].level, Some(0));
        assert!(history.after(130, 128).1.is_empty());
    }
}
