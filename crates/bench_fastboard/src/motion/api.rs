//! Public motion API (contract between the engine and the motion module). Signatures and documented behaviour
//! are the contract; the work is done by the private submodules (`robot`, `planner`, `executor`, `state`).

use super::compensation::Compensation;
use super::config::Settings;
use super::state::State;
use super::{MotionOutput, MoveTag, MAX_ACTUATORS};
use bench_config::smoothie::reader::ConfigDocument;

/// Why a move could not be queued. The robot layer turns these into the firmware's halting errors.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MoveError {
    /// The arm solution has no answer for the target (linear delta: `ERROR: LinearDelta illegal move. HALTED`).
    #[error("{0}")]
    IllegalMove(String),
    /// `Undefined feed rate` (rate 0) or `feed rate < 0`.
    #[error("{0}")]
    FeedRate(&'static str),
}

/// Why the motion settings could not be built from `config.ini`.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MotionConfigError {
    /// No actuator is configured.
    #[error("no actuator configured")]
    NoActuator,
}

/// Plane for arcs (G17/G18/G19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArcPlane {
    /// G17: X Y, linear Z.
    #[default]
    Xy,
    /// G18: X Z (firmware `select_plane(X, Z, Y)`: offsets in the order I, K), linear Y.
    Zx,
    /// G19: Y Z (offsets J, K), linear X.
    Yz,
}

/// One straight move request (`Robot::append_line` / `delta_move`).
#[derive(Debug, Clone, PartialEq)]
pub struct LineRequest {
    /// Machine target per axis (len = axis count); axes 3.. are in their raw unit (E: filament mm before scale).
    pub target: Vec<f64>,
    /// Nominal rate, mm/s (XYZ distance, or the aux axis distance for an aux-only move).
    pub rate_mm_s: f64,
    /// `true` for G0 (seek): no laser power, no extruder volumetric rate limit.
    pub seek: bool,
    /// Skip arm segmentation (`delta_move`, probing, homing).
    pub no_segmentation: bool,
    /// Caller tag copied to every produced block.
    pub tag: MoveTag,
}

/// One arc request (`Robot::append_arc`).
#[derive(Debug, Clone, PartialEq)]
pub struct ArcRequest {
    /// Machine target per axis.
    pub target: Vec<f64>,
    /// Centre offset from the start in the plane (I J or K words, mm), in plane order (first, second axis):
    /// G17 (I, J), G18 (I, K), G19 (J, K), as the firmware's `select_plane` orders them.
    pub offset: [f64; 2],
    /// Radius from the offsets (`hypot`).
    pub radius: f64,
    /// G2 is clockwise.
    pub clockwise: bool,
    /// Plane.
    pub plane: ArcPlane,
    /// Rate, mm/s.
    pub rate_mm_s: f64,
    /// Caller tag.
    pub tag: MoveTag,
}

/// The motion system of one board.
pub struct Motion {
    state: State,
}

impl Motion {
    /// Builds the motion system from the board's `config.ini` (`[motion control]`, `[planner]`, `[actuator]`,
    /// arm sections, `[linear delta]` etc., with the firmware defaults).
    pub fn from_config(config: &ConfigDocument) -> Result<Self, MotionConfigError> {
        Ok(Self { state: State::new(Settings::from_config(config)?) })
    }

    /// Configured actuator count (1..=6); also the axis count (axes 0..3 are X Y Z, then one axis per actuator).
    pub fn axis_count(&self) -> usize {
        self.state.s.n
    }

    /// Physical motor slot paired to the specified logical axis.
    pub fn slave_slot(&self, axis: usize) -> Option<usize> {
        self.state.s.slaves.get(axis).copied().flatten()
    }

    /// Steps per mm of each actuator (for `A` declarations and M92).
    pub fn steps_per_mm(&self) -> [f64; MAX_ACTUATORS] {
        self.state.s.steps_per_mm.map(f64::from)
    }

    /// M92: sets steps per mm of an actuator (keeps the current position).
    pub fn set_steps_per_mm(&mut self, actuator: usize, value: f64) {
        if actuator < self.state.s.n && value > 0.0 {
            self.state.change_steps_per_mm(actuator, value as f32);
        }
    }

    /// Backlash compensation: on or off, and `backlash_mm` per actuator (M425).
    pub fn backlash(&self) -> (bool, [f32; MAX_ACTUATORS]) {
        (self.state.s.backlash_enabled, self.state.s.backlash_mm)
    }

    /// M425 P: backlash compensation on or off for every actuator.
    pub fn set_backlash_enabled(&mut self, on: bool) {
        self.state.s.backlash_enabled = on;
    }

    /// M425 X..: `set_backlash_mm` of one actuator.
    pub fn set_backlash_mm(&mut self, actuator: usize, mm: f32) {
        if actuator < MAX_ACTUATORS {
            self.state.s.backlash_mm[actuator] = mm;
        }
    }

    /// Machine position of the last queued milestone (`machine_position` before compensation), per axis.
    pub fn milestone(&self) -> &[f64] {
        &self.state.machine_position
    }

    /// Machine position from the steps actually executed so far (forward kinematics), per axis.
    pub fn executed_position(&self) -> Vec<f64> {
        self.state.executed_position()
    }

    /// Pulses made since boot per actuator (`get_step_count`, the `RAW:` line of `get pos`).
    pub fn raw_steps(&self) -> [i64; MAX_ACTUATORS] {
        self.state.raw_steps
    }

    /// Steps executed so far per actuator (the counters the board reports in State records).
    pub fn executed_steps(&self) -> [i64; MAX_ACTUATORS] {
        self.state.executed_steps
    }

    /// Actuator positions (mm or degrees) from executed steps (`get_current_pos` for M114.1-4 actuator forms).
    pub fn executed_actuator_position(&self) -> [f64; MAX_ACTUATORS] {
        self.state.actuator_positions().map(f64::from)
    }

    /// Scale applied to an aux axis when converted to actuator units (extruder `e_scale`); default 1.
    /// Like the Extruder module's M200/M221, the axis' last milestone is rescaled by new/old so the next move
    /// does not jump; its executed step counter follows the rescaled milestone (report a State).
    pub fn set_axis_scale(&mut self, axis: usize, scale: f64) {
        self.state.set_axis_scale(axis, scale as f32);
    }

    /// Per axis rate limit override, mm/s (M203); `None` keeps the configured value.
    /// Axes 0..3 set the Cartesian X Y Z caps (`M203 X Y Z`), other axes their actuator max rate.
    pub fn set_max_rate(&mut self, axis: usize, rate_mm_s: f64) {
        if axis < 3 {
            self.state.s.max_speeds[axis] = rate_mm_s as f32;
        } else {
            self.set_actuator_max_rate(axis, rate_mm_s);
        }
    }

    /// M203.1: actuator max rate, mm/s (re-checked against the step frequency).
    pub fn set_actuator_max_rate(&mut self, actuator: usize, rate_mm_s: f64) {
        if actuator < self.state.s.n {
            self.state.s.max_rate[actuator] = rate_mm_s as f32;
            self.state.s.check_max_actuator_speed(actuator);
        }
    }

    /// M203 P: overall speed cap, mm/s (`<= 0.1` turns it off).
    pub fn set_max_speed(&mut self, rate_mm_s: f64) {
        self.state.s.max_speed = if rate_mm_s <= 0.1 { 0.0 } else { rate_mm_s as f32 };
    }

    /// Default acceleration, mm/s² (M204 S).
    pub fn set_acceleration(&mut self, acceleration: f64) {
        self.state.s.default_acceleration = (acceleration as f32).max(1.0);
    }

    /// M204 X Y Z A..: per actuator acceleration, mm/s²; `None` or `<= 0` uses the default.
    pub fn set_actuator_acceleration(&mut self, actuator: usize, acceleration: Option<f64>) {
        if actuator < self.state.s.n {
            self.state.s.acceleration[actuator] = match acceleration {
                Some(a) if a > 0.0 => a as f32,
                _ => -1.0,
            };
        }
    }

    /// Junction deviation (M205 X), Z junction deviation (M205 Z), minimum planner speed (M205 S).
    pub fn set_junction(
        &mut self,
        junction_deviation: Option<f64>,
        z_junction_deviation: Option<f64>,
        minimum_planner_speed: Option<f64>,
    ) {
        let s = &mut self.state.s;
        if let Some(jd) = junction_deviation {
            s.junction_deviation = (jd as f32).max(0.0);
        }
        if let Some(z) = z_junction_deviation {
            s.z_junction_deviation = if z <= -1.0 { -1.0 } else { z as f32 };
        }
        if let Some(v) = minimum_planner_speed {
            s.minimum_planner_speed = (v as f32).max(0.0);
        }
    }

    /// M665 arm options (`set_optional`), then the current values (`get_optional`, ascending letters).
    pub fn set_arm_options(&mut self, options: &[(char, f32)]) -> Vec<(char, f64)> {
        if !options.is_empty() {
            self.state.s.arm.set_options(options);
        }
        self.state.s.arm.options()
    }

    /// M665 S (delta segments per second) and U (mm per line segment; setting it zeroes the segments per
    /// second, like the firmware).
    pub fn set_segmentation(
        &mut self,
        delta_segments_per_second: Option<f64>,
        mm_per_line_segment: Option<f64>,
    ) {
        let s = &mut self.state.s;
        if let Some(v) = delta_segments_per_second {
            s.delta_segments_per_second = v as f32;
        }
        if let Some(v) = mm_per_line_segment {
            s.mm_per_line_segment = v as f32;
            s.delta_segments_per_second = 0.0;
        }
    }

    /// Homed state (enables the rotary delta actuator range check, as the firmware asks the endstops module).
    pub fn set_homed(&mut self, homed: bool) {
        self.state.homed = homed;
    }

    /// `Robot::disable_arm_solution`: while set, moves send X Y Z to the first three actuators unchanged (SCARA
    /// homing in actuator space); position resets still use the arm solution.
    pub fn set_arm_disabled(&mut self, disabled: bool) {
        self.state.disable_arm = disabled;
    }

    /// Current motion settings for M500/M503 output.
    pub fn settings_report(&self) -> MotionReport {
        let s = &self.state.s;
        let n = s.n;
        let wide = |v: &[f32]| v.iter().map(|x| f64::from(*x)).collect::<Vec<f64>>();
        MotionReport {
            steps_per_mm: wide(&s.steps_per_mm[..n]),
            is_extruder: s.is_extruder[..n].to_vec(),
            acceleration: f64::from(s.default_acceleration),
            actuator_acceleration: s.acceleration[..n]
                .iter()
                .map(|a| (*a > 0.0).then_some(f64::from(*a)))
                .collect(),
            junction: (
                f64::from(s.junction_deviation),
                f64::from(s.z_junction_deviation),
                f64::from(s.minimum_planner_speed),
            ),
            axis_max_speed: s.max_speeds.map(f64::from),
            max_speed: f64::from(s.max_speed),
            actuator_max_rate: wide(&s.max_rate[..n]),
            arm_options: s.arm.options(),
            delta_segments_per_second: f64::from(s.delta_segments_per_second),
            mm_per_line_segment: f64::from(s.mm_per_line_segment),
        }
    }

    /// `arm_solution->actuator_to_cartesian` (`get fk`); `None` when the arm has no answer.
    pub fn arm_forward(&self, actuators: [f32; 3]) -> Option<[f32; 3]> {
        self.state.s.arm.forward(actuators)
    }

    /// `arm_solution->cartesian_to_actuator` (`get ik`); `None` when the position is out of reach (the
    /// firmware prints NaN there).
    pub fn arm_inverse(&self, cartesian: [f32; 3]) -> Option<[f32; 3]> {
        self.state.s.arm.inverse(cartesian, self.state.homed).ok()
    }

    /// The halt message `cartesian_to_actuator` raises for `cartesian` (`halt_on_error` and no answer), if any:
    /// the firmware halts even for a `get ik` query.
    pub fn arm_inverse_halt(&self, cartesian: [f32; 3]) -> Option<&'static str> {
        match self.state.s.arm.inverse(cartesian, self.state.homed) {
            Err(super::kinematics::IkFailure::Halt(message)) => Some(message),
            _ => None,
        }
    }

    /// The arm is a linear or rotary delta (`must_be_homed` defaults to true on deltas).
    pub fn is_delta(&self) -> bool {
        self.state.s.arm.is_delta()
    }

    /// Actuator `i` is driven by an enabled extruder (`StepperMotor::is_extruder`).
    pub fn actuator_is_extruder(&self, i: usize) -> bool {
        i < self.state.s.n && self.state.s.is_extruder[i]
    }

    /// Queues a straight move. The move becomes milestones (segmented per the arm settings unless
    /// `no_segmentation`); milestones that do not fit in the planner queue stay pending until slots free.
    /// Returns `false` when the move is empty (nothing queued). The milestone becomes `target` right away
    /// when the move is accepted; like the firmware (`process_move`) it stays unchanged when nothing moved.
    /// `no_segmentation` is `delta_move`: a zero or negative rate is ignored (`Ok(false)`), not an error.
    /// On an error, segments queued before it stay queued: the caller halts with [`Motion::stop_now`].
    pub fn append_line(&mut self, request: &LineRequest) -> Result<bool, MoveError> {
        self.state.append_line(request)
    }

    /// Queues an arc (segmented like `Robot::append_arc`).
    pub fn append_arc(&mut self, request: &ArcRequest) -> Result<bool, MoveError> {
        self.state.append_arc(request)
    }

    /// Milestones computed but not yet in the planner queue. The engine sends `ok` only when this is 0.
    pub fn pending_milestones(&self) -> usize {
        self.state.planner.pending_count()
    }

    /// Blocks in the planner queue, including the executing one.
    pub fn queued_blocks(&self) -> usize {
        self.state.planner.queue.len()
    }

    /// Queue empty, nothing pending and no actuator moving.
    pub fn is_idle(&self) -> bool {
        self.state.planner.queue.is_empty()
            && self.state.planner.pending_count() == 0
            && self.state.exec.is_none()
    }

    /// Lets the queue start now (`wait_for_idle`, M400, G4, queue full). Ignored when the queue is empty (it
    /// does not latch for later blocks).
    pub fn force_start(&mut self) {
        if !self.state.planner.queue.is_empty() {
            self.state.force = true;
        }
    }

    /// Earliest simulated time after `now_us` at which [`Motion::advance`] would change something (queue start
    /// delay elapsing, a block boundary); `None` when idle, and while a feed hold holds (nothing changes until
    /// it is released).
    pub fn next_change_us(&self, now_us: u64) -> Option<u64> {
        self.state.next_change_us(now_us)
    }

    /// Executes motion from the current time up to `until_us`, appending outputs in time order. Pieces end at
    /// or before `until_us`; a piece is cut at `until_us` and continued by the next call.
    pub fn advance(&mut self, until_us: u64, out: &mut Vec<MotionOutput>) {
        self.state.advance(until_us, out);
    }

    /// Stops every actuator immediately (halt, probe contact): empties the queue and pending milestones and
    /// re-syncs the milestone from the executed steps (`reset_position_from_current_actuator_position`).
    /// Dropped blocks (including the executing one) get no `BlockFinished`.
    pub fn stop_now(&mut self) {
        self.state.stop_now();
    }

    /// Stops the given actuators (bit mask) for the rest of the executing and queued blocks (homing: one axis
    /// reached its endstop while the others continue). A block left without steps finishes at once (its
    /// `BlockFinished` comes with the next `advance`).
    pub fn stop_actuators(&mut self, mask: u8) {
        self.state.stop_actuators(mask);
    }

    /// Feed hold: ramps the executing motion down to a stop over the firmware's time and holds; `false` resumes.
    pub fn set_feed_hold(&mut self, hold: bool) {
        self.state.set_feed_hold(hold);
    }

    /// The feed hold is active (motion holding or ramping down).
    pub fn feed_hold(&self) -> bool {
        self.state.hold.active()
    }

    /// Sets the machine position of the given axes without motion (G92 family resets, G28.3, homing).
    /// Actuator step counters follow the inverse kinematics of the new position (the firmware's
    /// `reset_axis_position`), so executed steps change and the caller reports a State.
    pub fn reset_axis_position(&mut self, axis_values: &[(usize, f64)]) {
        self.state.reset_axis_position(axis_values);
    }

    /// Sets actuator positions directly (G28.4, delta homing), then derives the machine position.
    pub fn reset_actuator_position(&mut self, actuator_values: &[(usize, f64)]) {
        self.state.reset_actuator_position(actuator_values);
    }

    /// The active bed compensation transform (`compensationTransform`).
    pub fn compensation(&self) -> &Compensation {
        &self.state.compensation
    }

    /// Sets the transform without moving (`compensationTransform = ...`, also the restore after G28 and G38).
    pub fn set_compensation(&mut self, compensation: Compensation) {
        self.state.compensation = compensation;
    }

    /// Takes the transform out without moving (`compensationTransform = nullptr`, G38).
    pub fn take_compensation(&mut self) -> Compensation {
        std::mem::take(&mut self.state.compensation)
    }

    /// `compensated_machine_position` X Y Z (M114.5).
    pub fn compensated_xyz(&self) -> [f32; 3] {
        [self.state.compensated[0], self.state.compensated[1], self.state.compensated[2]]
    }

    /// `Robot::disable_segmentation`.
    pub fn set_segmentation_disabled(&mut self, disabled: bool) {
        self.state.disable_segmentation = disabled;
    }

    /// `Robot::reset_compensated_machine_position`: when a transform is set, clears it and queues a milestone
    /// to the uncompensated machine position at `rate_mm_s` (or resets the position when that does not move).
    /// Does not wait for the move.
    pub fn reset_compensated_machine_position(
        &mut self,
        rate_mm_s: f32,
        tag: MoveTag,
    ) -> Result<(), MoveError> {
        if !self.state.compensation.is_set() {
            return Ok(());
        }
        self.state.compensation = Compensation::None;
        let target = self.state.machine_f32();
        let moved = self.state.append_milestone(&target, rate_mm_s, tag);
        self.state.note_queue();
        if !moved? {
            let xyz: Vec<(usize, f64)> =
                (0..3.min(self.state.s.n)).map(|i| (i, f64::from(target[i]))).collect();
            self.state.reset_axis_position(&xyz);
        }
        Ok(())
    }

    /// Signed direction of a still-moving motor in the current block.
    /// Queued destinations can reverse the direction or cancel travel entirely.
    pub(crate) fn motor_negative(&self, axis: usize) -> Option<bool> {
        let exec = self.state.exec.as_ref()?;
        let motor = (0..3).find(|&i| self.slave_slot(i) == Some(axis)).unwrap_or(axis);
        let steps = *exec.profile.steps.get(motor)?;
        if exec.frozen & (1 << motor) != 0 || steps == exec.emitted[motor] {
            return None;
        }
        Some(steps < 0)
    }

    /// Current nominal speed of the executing block, mm/s (feed hold ramp, `?` `F:` field); 0 when idle.
    pub fn current_speed_mm_s(&self) -> f64 {
        self.state.exec.as_ref().map_or(0.0, |e| f64::from(e.profile.nominal_speed))
    }

    /// Simulated time of the last [`Motion::advance`] (blocks queued now count their start delay from it).
    pub fn now_us(&self) -> u64 {
        self.state.clock_us
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> &State {
        &self.state
    }
}

/// Values printed by M500/M503 (`;Steps per unit`, `;Acceleration`, `;Junction`, `;Max feedrates`, `;Optional
/// arm solution`), in the firmware's units exactly as `Robot::handle_M500` reads them (the printer converts).
#[derive(Debug, Clone, PartialEq)]
pub struct MotionReport {
    /// Steps per mm per actuator.
    pub steps_per_mm: Vec<f64>,
    /// Actuator driven by an enabled extruder (skipped in M92, M204 and M203.1 lines).
    pub is_extruder: Vec<bool>,
    /// Default acceleration, mm/s².
    pub acceleration: f64,
    /// Per actuator acceleration (mm/s²), `None` when it uses the default (firmware value `<= 0`).
    pub actuator_acceleration: Vec<Option<f64>>,
    /// XY junction deviation, Z junction deviation (`-1` when unset, as the firmware stores it), minimum
    /// planner speed (mm/s).
    pub junction: (f64, f64, f64),
    /// Cartesian axis max speeds X Y Z, mm/s (firmware `max_speeds`, config value / 60).
    pub axis_max_speed: [f64; 3],
    /// Overall speed cap (M203 P), mm/s; 0 when off.
    pub max_speed: f64,
    /// Actuator max rates, mm/s (`get_max_rate`).
    pub actuator_max_rate: Vec<f64>,
    /// Arm solution optional values (`get_optional`, M665), ascending letters; empty for Cartesian.
    pub arm_options: Vec<(char, f64)>,
    /// `delta_segments_per_second` (M665 S).
    pub delta_segments_per_second: f64,
    /// `mm_per_line_segment` (M665 U).
    pub mm_per_line_segment: f64,
}
