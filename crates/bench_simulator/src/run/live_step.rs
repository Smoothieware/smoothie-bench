//! An exact additional simulated interval for a paused, settled live board.
use super::Simulation;
use bench_types::snapshot::{BoardPhase, CommandError};

impl Simulation {
    pub(super) fn arm_live_step(&mut self, duration_us: u64) -> Result<(), CommandError> {
        if duration_us == 0 {
            return Err(CommandError::new("command.invalid_argument", "step duration must be positive"));
        }
        if !self.can_step_live() {
            return Err(CommandError::new(
                "command.invalid_state",
                "step requires a paused live session with the boards held at their grant limits",
            ));
        }
        if self
            .boards
            .iter()
            .any(|board| board.held_limit_us.is_some_and(|origin| origin.checked_add(duration_us).is_none()))
        {
            return Err(CommandError::new("command.invalid_argument", "step exceeds simulated time range"));
        }
        for board in &mut self.boards {
            board.step_target_us = board.held_limit_us.and_then(|origin| origin.checked_add(duration_us));
        }
        self.flow_sampled_ms = None;
        Ok(())
    }

    pub(super) fn can_step_live(&self) -> bool {
        !self.is_replay
            && self.paused
            && self.failed.is_none()
            && !self.compatibility_blocked()
            && !self.boards.is_empty()
            && self.boards.iter().all(|board| {
                board.phase == BoardPhase::Running
                    && board.step_target_us.is_none()
                    && board.held_limit_us.is_some_and(|limit| limit >= board.granted_us)
            })
    }

    pub(super) fn is_live_stepping(&self) -> bool {
        self.boards.iter().any(|board| board.step_target_us.is_some())
    }

    pub(super) fn cancel_live_step(&mut self) {
        if self.is_live_stepping() {
            for board in &mut self.boards {
                board.step_target_us = None;
            }
            self.flow_sampled_ms = None;
        }
    }

    pub(super) fn complete_live_steps(&mut self) {
        let was_stepping = self.is_live_stepping();
        for board in &mut self.boards {
            if board.step_target_us.zip(board.held_limit_us).is_some_and(|(target, held)| held >= target) {
                board.step_target_us = None;
            }
        }
        if was_stepping && !self.is_live_stepping() {
            self.flow_sampled_ms = None;
            self.publish.mark_dirty();
        }
    }
}
