//! Homing detection (spec 03 3.13): a per-axis state machine that follows what a homing cycle looks like from
//! outside the firmware. `Approaching` while an unhomed axis moves toward its home end, `Triggered` when the
//! home-end endstop triggers, `BackOff` when the axis then moves away, `Done` when the endstop triggers again
//! after the back-off (the slow approach of a firmware homing cycle) or a full-state record shows the firmware's
//! position jumping (a recording or board whose state carries the firmware's own position). Every transition is
//! logged.
//!
//! The tracker also tells position verification that a firmware position change after motion is a homing
//! jump rather than a step mismatch: during homing the firmware resets its position after the back-off steps,
//! so a discrepancy while an axis is `Triggered` or `BackOff` is absorbed by the offset, not adopted.
use crate::machine::Machine;
use crate::sensors::travel::ENDSTOP_REACTION_ALLOWANCE;
use bench_config::definition::{HomeDirection, KinematicsDefinition};
use bench_ingest::event::HomingMotion;
use bench_types::warning::{self, WarningSeverity};
use bench_types::BoardId;
use bench_types::LogEvent;

/// Firmware-announced approach or backoff and its matching sampling delay.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct ActiveHoming {
    pub(crate) board: BoardId,
    token: u32,
    pub(crate) motion: HomingMotion,
    pub(crate) debounce_polls: u32,
}

/// Homing state of one axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum HomingPhase {
    /// Nothing homing-like is happening.
    #[default]
    Idle,
    /// The unhomed axis moves toward its home end.
    Approaching,
    /// The home endstop triggered.
    Triggered,
    /// The axis moves away from the triggered endstop.
    BackOff,
    /// The firmware's position jumped: the axis is homed.
    Done,
}

/// Per-axis homing phases.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HomingTracker {
    phases: Vec<HomingPhase>,
    /// Per axis, while the approach that completed homing may still be moving: the furthest position reached
    /// toward the home end (signed so that larger is further).
    reach: Vec<Option<f64>>,
}

impl HomingTracker {
    /// All axes idle.
    #[must_use]
    pub fn new(axes: usize) -> Self {
        Self { phases: vec![HomingPhase::Idle; axes], reach: vec![None; axes] }
    }

    /// Phase of an axis.
    #[must_use]
    pub fn phase(&self, axis: usize) -> HomingPhase {
        self.phases.get(axis).copied().unwrap_or_default()
    }

    /// Whether any axis has seen its endstop and not finished (a position jump is expected).
    #[must_use]
    pub fn engaged(&self) -> bool {
        self.phases.iter().any(|p| matches!(p, HomingPhase::Triggered | HomingPhase::BackOff))
    }

    /// During the final approach only, allow time for the firmware to read the switch.
    pub(crate) fn following(&self, axis: usize) -> bool {
        self.reach[axis].is_some()
    }

    /// Back to idle (new generation, reset).
    pub fn reset(&mut self) {
        self.phases.fill(HomingPhase::Idle);
        self.stop_following();
    }

    /// The firmware has set its position: the homing shifts no longer follow the motion.
    pub(crate) fn stop_following(&mut self) {
        self.reach.fill(None);
    }

    /// Moves an axis to `to`; returns whether the phase changed.
    pub fn set(&mut self, axis: usize, to: HomingPhase) -> bool {
        match self.phases.get_mut(axis) {
            Some(phase) if *phase != to => {
                *phase = to;
                true
            }
            _ => false,
        }
    }
}

impl Machine {
    pub(crate) fn announce_homing(&mut self, board: &BoardId, token: u32, motion: Option<HomingMotion>) {
        if let Some(motion) = motion {
            self.sensors.active_homing =
                Some(ActiveHoming { board: board.clone(), token, motion, debounce_polls: 0 });
            if motion.backing_off {
                self.begin_homing_backoff(board, motion);
            }
        } else if self
            .sensors
            .active_homing
            .as_ref()
            .is_some_and(|active| active.board == *board && active.token == token)
        {
            self.sensors.active_homing = None;
        }
    }

    pub(crate) fn announce_homing_debounce(&mut self, board: &BoardId, token: u32, polls: u32) {
        if let Some(active) = self
            .sensors
            .active_homing
            .as_mut()
            .filter(|active| active.board == *board && active.token == token)
        {
            active.debounce_polls = polls;
        }
    }

    /// An endstop already pressed at the start has no first activation edge. The firmware's backoff
    /// announcement confirms its fast approach finished, so the subsequent activation can complete homing.
    fn begin_homing_backoff(&mut self, board: &BoardId, motion: HomingMotion) {
        for index in 0..self.def.axes.len() {
            let axis = &self.def.axes[index];
            let coupled_z = matches!(self.def.kinematics, KinematicsDefinition::RotaryDelta(_))
                && motion.includes_axis('z')
                && matches!(axis.axis_id.0, 'x' | 'y');
            if (!motion.includes_axis(axis.axis_id.0) && !coupled_z) || self.state.homed[index] {
                continue;
            }
            let pressed = self.def.endstops.iter().zip(&self.state.endstops).any(|(endstop, switch)| {
                endstop.axis == axis.axis_id
                    && switch.triggered
                    && endstop.is_homing_end(&self.def, axis)
                    && self
                        .state
                        .inputs
                        .iter()
                        .any(|input| input.input_id == endstop.input && input.board == *board)
            });
            if pressed {
                self.homing_transition(
                    index,
                    HomingPhase::BackOff,
                    "firmware is backing off a pressed endstop",
                );
            }
        }
    }

    /// Follows axis motion after a pose update (approach and back-off).
    pub(crate) fn track_homing_motion(&mut self) {
        self.follow_homing_stop();
        for axis in 0..self.def.axes.len() {
            let delta = self.state.axis_positions[axis] - self.sensors.axis_values[axis];
            if delta.abs() <= f64::MIN_POSITIVE {
                continue;
            }
            let toward = match self.def.axes[axis].home_direction {
                HomeDirection::Min => delta < 0.0,
                HomeDirection::Max => delta > 0.0,
                HomeDirection::None => continue,
            };
            let phase = self.sensors.homing.phase(axis);
            let next = match (phase, toward) {
                (HomingPhase::Idle, true) if !self.state.homed[axis] => HomingPhase::Approaching,
                (HomingPhase::Triggered, false) => HomingPhase::BackOff,
                _ => continue,
            };
            self.homing_transition(axis, next, if toward { "moving toward home" } else { "moving away" });
        }
    }

    /// The firmware sets its position once the slow approach has stopped, a little past the second trigger
    /// (spec 03 3.13). Until a homed axis moves back off, every further step toward home moves that point, for
    /// all axes still being followed (a delta's towers stop one after another and move all three axes).
    fn follow_homing_stop(&mut self) {
        let mut advanced = false;
        let mut backed_off = false;
        for axis in 0..self.def.axes.len() {
            let Some(furthest) = self.sensors.homing.reach[axis] else { continue };
            let reach = self.toward_home(axis);
            if reach > furthest {
                self.sensors.homing.reach[axis] = Some(reach);
                advanced = true;
            }
            backed_off |= reach < furthest - ENDSTOP_REACTION_ALLOWANCE;
        }
        if backed_off {
            self.sensors.homing.stop_following();
        } else if advanced {
            self.set_homing_shifts();
        }
    }

    /// The axis position, signed so that larger is further toward its home end.
    fn toward_home(&self, axis: usize) -> f64 {
        let sign = if self.def.axes[axis].home_direction == HomeDirection::Min { -1.0 } else { 1.0 };
        sign * self.state.axis_positions[axis]
    }

    /// Puts the firmware's home value at the current position of every followed axis.
    fn set_homing_shifts(&mut self) {
        for axis in 0..self.def.axes.len() {
            if self.sensors.homing.reach[axis].is_some() {
                self.state.homing_shift[axis] = self.state.axis_positions[axis]
                    - self.state.firmware_offset[axis]
                    - self.def.axes[axis].home_position;
            }
        }
    }

    /// An endstop changed: a home-end endstop triggering puts its axis in `Triggered`.
    pub(crate) fn homing_endstop(&mut self, endstop: usize, triggered: bool) {
        let definition = &self.def.endstops[endstop];
        let Some(axis) = self.def.axes.iter().position(|a| a.axis_id == definition.axis) else { return };
        let home_end = definition.is_homing_end(&self.def, &self.def.axes[axis]);
        if !(triggered && home_end) {
            return;
        }
        if self.sensors.homing.phase(axis) == HomingPhase::BackOff {
            self.homing_complete(axis);
        } else {
            self.homing_transition(axis, HomingPhase::Triggered, "home endstop triggered");
        }
    }

    /// The home endstop triggered again after a back-off: the firmware's slow approach ended, and it sets the
    /// axis to its home position at that point. This is the detection that works with the real firmware, whose
    /// full-state positions are pulse counts and never jump (spec 02 2.7.2: the firmware's own position is not in
    /// the stream).
    fn homing_complete(&mut self, axis: usize) {
        self.state.homed[axis] = true;
        self.sensors.homing.reach[axis] = Some(self.toward_home(axis));
        self.set_homing_shifts();
        self.homing_transition(axis, HomingPhase::Done, "home endstop triggered again after the back-off");
        let message = format!(
            "axis {} homed: its home endstop triggered, released and triggered again (approach, back-off, slow approach)",
            self.def.axes[axis].axis_id.0
        );
        self.warn(warning::MACHINE_HOMING_DETECTED, WarningSeverity::Info, None, message);
    }

    /// Homing phase of an axis (index into `MachineDefinition::axes`).
    #[must_use]
    pub fn homing_phase(&self, axis: usize) -> HomingPhase {
        self.sensors.homing.phase(axis)
    }

    /// The firmware position of `axis` jumped (verification marked it homed).
    pub(crate) fn homing_done(&mut self, axis: usize) {
        self.homing_transition(axis, HomingPhase::Done, "firmware position jumped");
    }

    /// Whether any axis has seen its home endstop trigger and has not finished homing.
    pub(crate) fn homing_engaged(&self) -> bool {
        self.sensors.homing.engaged()
    }

    fn homing_transition(&mut self, axis: usize, to: HomingPhase, because: &str) {
        let from = self.sensors.homing.phase(axis);
        if self.sensors.homing.set(axis, to) {
            self.logger.log(LogEvent::Decision {
                topic: "machine.homing".into(),
                chosen: format!("axis {} {from:?} -> {to:?}", self.def.axes[axis].axis_id.0),
                because: because.to_owned(),
            });
        }
    }
}
