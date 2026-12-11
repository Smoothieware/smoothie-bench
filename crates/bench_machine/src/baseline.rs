//! What a recording started mid-generation cannot get from the firmware's records: where the machine physically
//! was, which axes were homed and how the firmware's coordinates related to the physical ones.
use crate::declarations::Declarations;
use crate::machine::{Machine, MachineOutput};
use crate::state::Trust;
use bench_ingest::event::Generation;
use bench_types::BoardId;
use serde::{Deserialize, Serialize};

/// One actuator's counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActuatorBaseline {
    /// Board that drives it.
    pub board: BoardId,
    /// Index on that board.
    pub actuator: u8,
    /// Net steps of the generation.
    pub steps: i64,
    /// Physical coordinate when `steps` was zero.
    pub base_position: f64,
    /// Forward steps of the generation.
    pub up: u64,
    /// Backward steps of the generation.
    pub down: u64,
    /// Firmware position minus bench steps.
    pub firmware_step_offset: i64,
}

/// The motion state of a machine at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    /// Per actuator.
    pub actuators: Vec<ActuatorBaseline>,
    /// Per axis.
    pub homed: Vec<bool>,
    /// Per axis.
    pub firmware_offset: Vec<f64>,
    /// Per axis (absent in recordings made before it existed).
    #[serde(default)]
    pub homing_shift: Vec<f64>,
}

impl Machine {
    /// The current motion state.
    #[must_use]
    pub fn baseline(&self) -> Baseline {
        let actuators = self.state.actuators.iter().map(|a| ActuatorBaseline {
            board: a.board.clone(),
            actuator: a.actuator.0,
            steps: a.steps,
            base_position: a.base_position,
            up: a.step_total_forward,
            down: a.step_total_backward,
            firmware_step_offset: a.firmware_step_offset,
        });
        Baseline {
            actuators: actuators.collect(),
            homed: self.state.homed.clone(),
            firmware_offset: self.state.firmware_offset.clone(),
            homing_shift: self.state.homing_shift.clone(),
        }
    }

    /// [`Machine::on_generation`] for a recording that started mid-generation: the board's input levels are
    /// those of the restored pose. Writing the power-on levels first would leave a switch that was resting
    /// triggered written as released, so its real release would never be sent.
    pub fn on_generation_restored(
        &mut self,
        board: &BoardId,
        generation: Generation,
        declarations: &Declarations,
        baseline: &Baseline,
    ) -> &[MachineOutput] {
        self.on_generation(board, generation, declarations);
        self.restore_baseline(board, baseline);
        self.out.retain(|output| match output {
            MachineOutput::InputOverride(written, _) | MachineOutput::InputRelease { board: written, .. } => {
                written != board
            }
            _ => true,
        });
        self.write_all_inputs(board, self.state.time);
        &self.out
    }

    /// Puts `board`'s part of the machine in `baseline`; call it after the board's generation started (a new
    /// generation zeroes the counts). Steps may be missing between the baseline and the first record, so the
    /// board's next full-state record is adopted without a mismatch warning.
    pub fn restore_baseline(&mut self, board: &BoardId, baseline: &Baseline) {
        let Some(b) = self.board_index(board) else { return };
        for saved in baseline.actuators.iter().filter(|a| &a.board == board) {
            let found = self
                .state
                .actuators
                .iter()
                .position(|a| a.board == saved.board && a.actuator.0 == saved.actuator);
            let Some(index) = found else { continue };
            let a = &mut self.state.actuators[index];
            a.steps = saved.steps;
            a.base_position = saved.base_position;
            a.step_total_forward = saved.up;
            a.step_total_backward = saved.down;
            a.firmware_step_offset = saved.firmware_step_offset;
            self.update_position(index);
        }
        if baseline.homed.len() == self.state.homed.len() {
            self.state.homed.clone_from(&baseline.homed);
        }
        if baseline.firmware_offset.len() == self.state.firmware_offset.len() {
            self.state.firmware_offset.clone_from(&baseline.firmware_offset);
        }
        if baseline.homing_shift.len() == self.state.homing_shift.len() {
            self.state.homing_shift.clone_from(&baseline.homing_shift);
        }
        self.state.boards[b].trust = Trust::Degraded;
        // Settle at the restored pose first: the jump from the power-on pose is not a switch transition.
        self.recompute_pose();
        self.settle_endstops();
        self.refresh_pose();
    }
}
