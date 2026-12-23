//! Motion state shared by the Robot-level code ([`super::robot`]), the planner and the executor: positions,
//! actuator milestones and step counters, and the position resets (`Robot::reset_axis_position`,
//! `reset_actuator_position`, `reset_position_from_current_actuator_position`, `StepperMotor::change_*`).

use super::compensation::Compensation;
use super::config::Settings;
use super::executor::Exec;
use super::hold::Hold;
use super::planner::Planner;
use super::MAX_ACTUATORS;

/// Everything the motion system keeps.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools, reason = "independent firmware flags")]
pub(super) struct State {
    /// Settings.
    pub s: Settings,
    /// `machine_position` per axis (values are `f32`-exact).
    pub machine_position: Vec<f64>,
    /// `compensated_machine_position`: the last accepted milestone with the compensation transform applied.
    pub compensated: [f32; MAX_ACTUATORS],
    /// `Robot::compensationTransform`.
    pub compensation: Compensation,
    /// `Robot::disable_segmentation` (probing): straight moves are one segment.
    pub disable_segmentation: bool,
    /// `StepperMotor::last_milestone_mm`.
    pub last_milestone_mm: [f32; MAX_ACTUATORS],
    /// `StepperMotor::last_milestone_steps`.
    pub last_milestone_steps: [i64; MAX_ACTUATORS],
    /// `StepperMotor::last_direction`: 0 before the first move, 1 negative, 2 positive (backlash).
    pub last_direction: [u8; MAX_ACTUATORS],
    /// Steps executed per actuator (`step_count - step_count_homed`).
    pub executed_steps: [i64; MAX_ACTUATORS],
    /// Pulses made since boot (`StepperMotor::step_count`): never redefined by position changes.
    pub raw_steps: [i64; MAX_ACTUATORS],
    /// Aux axis scale (extruder `e_scale`).
    pub axis_scale: [f32; MAX_ACTUATORS],
    /// Homed (rotary delta angle range check).
    pub homed: bool,
    /// `Robot::disable_arm_solution` (SCARA homing): X Y Z milestones go to the actuators unchanged.
    pub disable_arm: bool,
    /// Planner queue.
    pub planner: Planner,
    /// Simulated time of the last `advance`.
    pub clock_us: u64,
    /// The executing block (always `planner.queue[0]`).
    pub exec: Option<Exec>,
    /// When the queue became non-empty.
    pub nonempty_since: Option<u64>,
    /// `allow_fetch`: the step ticker may take blocks.
    pub allow_fetch: bool,
    /// `wait_for_idle` asked the queue to start.
    pub force: bool,
    /// Feed hold.
    pub hold: Hold,
}

impl State {
    /// Fresh state at X0 Y0 Z0 (actuator milestones from the inverse kinematics of the origin).
    pub fn new(s: Settings) -> Self {
        let n = s.n;
        let hold = Hold::new(s.step_frequency);
        let mut state = Self {
            s,
            machine_position: vec![0.0; n],
            compensated: [0.0; MAX_ACTUATORS],
            compensation: Compensation::None,
            disable_segmentation: false,
            last_milestone_mm: [0.0; MAX_ACTUATORS],
            last_milestone_steps: [0; MAX_ACTUATORS],
            last_direction: [0; MAX_ACTUATORS],
            executed_steps: [0; MAX_ACTUATORS],
            raw_steps: [0; MAX_ACTUATORS],
            axis_scale: [1.0; MAX_ACTUATORS],
            homed: false,
            disable_arm: false,
            planner: Planner::default(),
            clock_us: 0,
            exec: None,
            nonempty_since: None,
            allow_fetch: false,
            force: false,
            hold,
        };
        state.sync_primary_milestones();
        state
    }

    /// `machine_position` as `f32` (fills to [`MAX_ACTUATORS`]).
    pub fn machine_f32(&self) -> [f32; MAX_ACTUATORS] {
        let mut out = [0.0; MAX_ACTUATORS];
        for (o, v) in out.iter_mut().zip(&self.machine_position) {
            *o = *v as f32;
        }
        out
    }

    /// Sets `machine_position` from `f32` values.
    pub fn set_machine(&mut self, values: &[f32; MAX_ACTUATORS]) {
        for (m, v) in self.machine_position.iter_mut().zip(values) {
            *m = f64::from(*v);
        }
    }

    /// `StepperMotor::change_last_milestone`: the milestone moves without motion and the step counter is
    /// redefined so the current position equals the milestone.
    pub fn change_last_milestone(&mut self, i: usize, mm: f32) {
        self.last_milestone_mm[i] = mm;
        self.last_milestone_steps[i] = (mm * self.s.steps_per_mm[i]).round() as i64;
        self.executed_steps[i] = self.last_milestone_steps[i];
    }

    /// `StepperMotor::change_steps_per_mm`.
    pub fn change_steps_per_mm(&mut self, i: usize, steps_per_mm: f32) {
        self.s.steps_per_mm[i] = steps_per_mm;
        self.last_milestone_steps[i] = (self.last_milestone_mm[i] * steps_per_mm).round() as i64;
        self.executed_steps[i] = self.last_milestone_steps[i];
        self.s.check_max_actuator_speed(i);
    }

    /// Inverse kinematics of the compensated X Y Z into the first three actuator milestones (skipped when the
    /// arm has no answer).
    fn sync_primary_milestones(&mut self) {
        let c = [self.compensated[0], self.compensated[1], self.compensated[2]];
        if let Ok(a) = self.s.arm.inverse(c, self.homed) {
            for (i, v) in a.iter().enumerate().take(self.s.n) {
                self.change_last_milestone(i, *v);
            }
        }
    }

    /// Actuator positions from the executed steps (`get_current_position`).
    pub fn actuator_positions(&self) -> [f32; MAX_ACTUATORS] {
        std::array::from_fn(|i| {
            if i < self.s.n {
                self.executed_steps[i] as f32 / self.s.steps_per_mm[i]
            } else {
                0.0
            }
        })
    }

    /// Forward kinematics of the first three actuator positions (missing actuators read 0).
    pub fn forward(&self, a: &[f32; MAX_ACTUATORS]) -> Option<[f32; 3]> {
        self.s.arm.forward([a[0], a[1], a[2]])
    }

    /// Machine position from the executed steps, with the inverse compensation transform applied (what M114.1,
    /// M114.2 and `?` report).
    pub fn executed_position(&self) -> Vec<f64> {
        let a = self.actuator_positions();
        let mut cart =
            self.forward(&a).unwrap_or([self.compensated[0], self.compensated[1], self.compensated[2]]);
        self.compensation.apply(&mut cart, true);
        (0..self.s.n)
            .map(|i| if i < 3 { f64::from(cart[i]) } else { f64::from(a[i] / self.axis_scale[i]) })
            .collect()
    }

    /// `Robot::reset_position_from_current_actuator_position`.
    pub fn reset_position_from_current_actuator_position(&mut self) {
        let a = self.actuator_positions();
        if let Some(cart) = self.forward(&a) {
            self.compensated[..3].copy_from_slice(&cart);
        }
        let mut machine = self.machine_f32();
        machine[..3.min(self.s.n)].copy_from_slice(&self.compensated[..3.min(self.s.n)]);
        self.compensation.apply(&mut machine, true);
        self.sync_primary_milestones();
        for i in 3..self.s.n {
            let position = a[i] / self.axis_scale[i];
            machine[i] = position;
            self.compensated[i] = position;
            self.change_last_milestone(i, a[i]);
        }
        self.set_machine(&machine);
    }

    /// `Robot::reset_axis_position` for each `(axis, value)`. Aux axes take the axis scale into account
    /// (`G92 E` semantics of the Extruder module).
    pub fn reset_axis_position(&mut self, axis_values: &[(usize, f64)]) {
        let mut machine = self.machine_f32();
        let mut primary = false;
        for &(axis, value) in axis_values {
            if axis >= self.s.n {
                continue;
            }
            let value = value as f32;
            self.compensated[axis] = value;
            if axis < 3 {
                primary = true;
            } else {
                machine[axis] = value;
                self.change_last_milestone(axis, value * self.axis_scale[axis]);
            }
        }
        if primary {
            let k = 3.min(self.s.n);
            machine[..k].copy_from_slice(&self.compensated[..k]);
            self.compensation.apply(&mut machine, true);
            self.sync_primary_milestones();
        }
        self.set_machine(&machine);
    }

    /// `Robot::reset_actuator_position`; aux actuators are accepted too.
    pub fn reset_actuator_position(&mut self, actuator_values: &[(usize, f64)]) {
        for &(i, value) in actuator_values {
            if i < self.s.n && !value.is_nan() {
                self.change_last_milestone(i, value as f32);
            }
        }
        self.reset_position_from_current_actuator_position();
    }

    /// Extruder M200/M221: changes an aux axis scale and rescales its last milestone so no blob results.
    pub fn set_axis_scale(&mut self, axis: usize, scale: f32) {
        if !(3..self.s.n).contains(&axis) || scale <= 0.0 || !scale.is_finite() {
            return;
        }
        let delta = scale / self.axis_scale[axis];
        self.axis_scale[axis] = scale;
        let nm = self.last_milestone_mm[axis] * delta;
        self.change_last_milestone(axis, nm);
    }
}
