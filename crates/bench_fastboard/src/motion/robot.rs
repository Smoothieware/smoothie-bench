//! Robot-level move processing (`Robot::append_line`, `append_arc`, `delta_move`, `append_milestone` and the
//! step part of `Planner::append_block`), `f32` in the firmware's operation order.

use super::api::{ArcPlane, ArcRequest, LineRequest, MoveError};
use super::kinematics::IkFailure;
use super::planner::BlockSpec;
use super::state::State;
use super::{MoveTag, MAX_ACTUATORS};

/// `ARC_ANGULAR_TRAVEL_EPSILON`.
const ARC_ANGULAR_TRAVEL_EPSILON: f32 = 5e-7;

/// Firmware error text for a zero or negative feed rate.
fn feed_rate_error(rate: f32) -> MoveError {
    #[allow(clippy::float_cmp, reason = "the firmware picks the text with rate == 0")]
    let zero = rate == 0.0;
    MoveError::FeedRate(if zero { "Undefined feed rate" } else { "feed rate < 0" })
}

/// Plane axes `(axis_0, axis_1, linear axis)` as `Robot::select_plane` sets them.
pub(super) fn plane_axes(plane: ArcPlane) -> (usize, usize, usize) {
    match plane {
        ArcPlane::Xy => (0, 1, 2),
        ArcPlane::Zx => (0, 2, 1),
        ArcPlane::Yz => (1, 2, 0),
    }
}

impl State {
    /// The request target as `f32`, axes it does not give keep the current machine position.
    fn target_f32(&self, target: &[f64]) -> [f32; MAX_ACTUATORS] {
        let mut out = self.machine_f32();
        for (o, v) in out.iter_mut().zip(target).take(self.s.n) {
            *o = *v as f32;
        }
        out
    }

    /// Records when the queue became non-empty (start delay).
    pub(super) fn note_queue(&mut self) {
        if self.nonempty_since.is_none() && !self.planner.queue.is_empty() {
            self.nonempty_since = Some(self.clock_us);
        }
    }

    /// `Robot::append_line` (or `delta_move` with `no_segmentation`).
    pub fn append_line(&mut self, request: &LineRequest) -> Result<bool, MoveError> {
        let target = self.target_f32(&request.target);
        let rate = request.rate_mm_s as f32;
        let tag = request.tag;
        if request.no_segmentation {
            // delta_move: a zero or negative rate is ignored silently.
            if rate.is_nan() || rate <= 0.0 {
                return Ok(false);
            }
            let moved = self.append_milestone(&target, rate, tag);
            self.note_queue();
            let moved = moved?;
            if moved {
                self.set_machine(&target);
            }
            return Ok(moved);
        }
        if rate.is_nan() || rate <= 0.0 {
            return Err(feed_rate_error(rate));
        }
        let result = self.segment_line(&target, rate, tag);
        self.note_queue();
        let moved = result?;
        if moved {
            self.set_machine(&target);
        }
        Ok(moved)
    }

    /// The segmentation part of `append_line`.
    #[allow(clippy::float_cmp, reason = "X and Y words absent is approximated by unchanged X and Y targets")]
    fn segment_line(
        &mut self,
        target: &[f32; MAX_ACTUATORS],
        rate: f32,
        tag: MoveTag,
    ) -> Result<bool, MoveError> {
        let mp = self.machine_f32();
        let d = |i: usize| target[i] - mp[i];
        let millimeters_of_travel = (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt();
        if millimeters_of_travel < 0.00001 {
            return self.append_milestone(target, rate, tag);
        }
        let s = &self.s;
        let segments: u16 = if self.disable_segmentation
            || (!s.segment_z_moves && target[0] == mp[0] && target[1] == mp[1])
        {
            1
        } else if s.delta_segments_per_second > 1.0 {
            let seconds = millimeters_of_travel / rate;
            (s.delta_segments_per_second * seconds).ceil().max(1.0) as u16
        } else if s.mm_per_line_segment < 0.0001 {
            1
        } else {
            (millimeters_of_travel / s.mm_per_line_segment).ceil() as u16
        };
        let mut moved = false;
        if segments > 1 {
            let n = self.s.n;
            let mut segment_delta = [0.0_f32; MAX_ACTUATORS];
            for i in 0..n {
                segment_delta[i] = (target[i] - mp[i]) / f32::from(segments);
            }
            let mut segment_end = mp;
            for _ in 1..segments {
                for j in 0..n {
                    segment_end[j] += segment_delta[j];
                }
                let b = self.append_milestone(&segment_end, rate, tag)?;
                moved = moved || b;
            }
        }
        if self.append_milestone(target, rate, tag)? {
            moved = true;
        }
        Ok(moved)
    }

    /// `Robot::append_arc`.
    pub fn append_arc(&mut self, request: &ArcRequest) -> Result<bool, MoveError> {
        let rate = request.rate_mm_s as f32;
        if rate.is_nan() || rate <= 0.0 {
            return Err(feed_rate_error(rate));
        }
        let target = self.target_f32(&request.target);
        let result = self.arc_segments(request, &target, rate);
        self.note_queue();
        let moved = result?;
        if moved {
            self.set_machine(&target);
        }
        Ok(moved)
    }

    /// The segment loop of `append_arc`.
    fn arc_segments(
        &mut self,
        request: &ArcRequest,
        target: &[f32; MAX_ACTUATORS],
        rate: f32,
    ) -> Result<bool, MoveError> {
        let (p0, p1, p2) = plane_axes(request.plane);
        let n = self.s.n;
        let mp = self.machine_f32();
        let offset = [request.offset[0] as f32, request.offset[1] as f32];
        let radius = request.radius as f32;
        let center_axis0 = mp[p0] + offset[0];
        let center_axis1 = mp[p1] + offset[1];
        let linear_travel = target[p2] - mp[p2];
        let mut r_axis0 = -offset[0];
        let mut r_axis1 = -offset[1];
        let rt_axis0 = target[p0] - center_axis0;
        let rt_axis1 = target[p1] - center_axis1;

        let mut angular_travel =
            (r_axis0 * rt_axis1 - r_axis1 * rt_axis0).atan2(r_axis0 * rt_axis0 + r_axis1 * rt_axis1);
        let two_pi = 2.0 * std::f32::consts::PI;
        if request.clockwise {
            if angular_travel >= -ARC_ANGULAR_TRAVEL_EPSILON {
                angular_travel -= two_pi;
            }
        } else if angular_travel <= ARC_ANGULAR_TRAVEL_EPSILON {
            angular_travel += two_pi;
        }
        let at = angular_travel * radius;
        let millimeters_of_travel = (at * at + linear_travel.abs() * linear_travel.abs()).sqrt();
        if millimeters_of_travel < 0.00001 {
            return Ok(false);
        }

        let s = &self.s;
        let mut arc_segment = s.mm_per_arc_segment;
        if s.mm_max_arc_error > 0.0 && 2.0 * radius > s.mm_max_arc_error {
            let min_err_segment = 2.0 * (s.mm_max_arc_error * (2.0 * radius - s.mm_max_arc_error)).sqrt();
            if s.mm_per_arc_segment < min_err_segment {
                arc_segment = min_err_segment;
            }
        }
        // The firmware divides by zero here when no segment length results (undefined); one segment instead.
        let segments: u16 =
            if arc_segment > 0.0 { ((millimeters_of_travel / arc_segment).ceil() as u16).max(1) } else { 1 };
        let arc_correction = s.arc_correction;
        let theta_per_segment = angular_travel / f32::from(segments);
        let linear_per_segment = linear_travel / f32::from(segments);
        let mut abc_per_segment = [0.0_f32; MAX_ACTUATORS];
        for i in 3..n {
            abc_per_segment[i] = (target[i] - mp[i]) / f32::from(segments);
        }
        let cos_t = 1.0 - 0.5 * theta_per_segment * theta_per_segment;
        let sin_t = theta_per_segment;
        let mut arc_target = mp;
        let mut count: i8 = 0;
        let mut moved = false;
        for i in 1..segments {
            if f32::from(count) < arc_correction {
                let r_axisi = r_axis0 * sin_t + r_axis1 * cos_t;
                r_axis0 = r_axis0 * cos_t - r_axis1 * sin_t;
                r_axis1 = r_axisi;
                count = count.saturating_add(1);
            } else {
                let cos_ti = (f32::from(i) * theta_per_segment).cos();
                let sin_ti = (f32::from(i) * theta_per_segment).sin();
                r_axis0 = -offset[0] * cos_ti + offset[1] * sin_ti;
                r_axis1 = -offset[0] * sin_ti - offset[1] * cos_ti;
                count = 0;
            }
            arc_target[p0] = center_axis0 + r_axis0;
            arc_target[p1] = center_axis1 + r_axis1;
            arc_target[p2] += linear_per_segment;
            for a in 3..n {
                arc_target[a] += abc_per_segment[a];
            }
            let b = self.append_milestone(&arc_target, rate, request.tag)?;
            moved = moved || b;
        }
        if self.append_milestone(target, rate, request.tag)? {
            moved = true;
        }
        Ok(moved)
    }

    /// `Robot::append_milestone` plus the step part of `Planner::append_block`: returns whether the milestone
    /// was accepted (it may still produce no steps, like the firmware). `machine_target` is before the
    /// compensation transform; deltas, kinematics and the new compensated position use the transformed target.
    #[allow(clippy::float_cmp, reason = "the firmware tests aux deltas with d != 0 exactly")]
    #[allow(clippy::needless_range_loop, reason = "per-actuator arrays, as the firmware")]
    pub fn append_milestone(
        &mut self,
        machine_target: &[f32; MAX_ACTUATORS],
        rate_mm_s: f32,
        tag: MoveTag,
    ) -> Result<bool, MoveError> {
        let mut transformed = *machine_target;
        self.compensation.apply(&mut transformed, false);
        let target = &transformed;
        let n = self.s.n;
        let mut deltas = [0.0_f32; MAX_ACTUATORS];
        let mut any = false;
        let mut sos = 0.0_f32;
        for i in 0..n {
            deltas[i] = target[i] - self.compensated[i];
            if deltas[i].abs() < 0.0001 {
                continue;
            }
            any = true;
            if i < 3 {
                sos += deltas[i] * deltas[i];
            }
        }
        if !any {
            return Ok(false);
        }
        let auxilliary_move = (0..3).all(|i| deltas[i].abs() < 0.0001);
        let mut distance = if auxilliary_move { 0.0 } else { sos.sqrt() };
        if !auxilliary_move && distance < 0.00001 {
            return Ok(false);
        }
        let mut rate = rate_mm_s;
        let mut unit_vec = [0.0_f32; 3];
        if !auxilliary_move {
            for i in 0..3 {
                unit_vec[i] = deltas[i] / distance;
                let max = self.s.max_speeds[i];
                if max > 0.0 {
                    let axis_speed = (unit_vec[i] * rate).abs();
                    if axis_speed > max {
                        rate *= max / axis_speed;
                    }
                }
            }
            if self.s.max_speed > 0.1 && rate > self.s.max_speed {
                rate = self.s.max_speed;
            }
        }

        let mut actuator_pos = [0.0_f32; MAX_ACTUATORS];
        let ik = if self.disable_arm {
            Ok([target[0], target[1], target[2]])
        } else {
            self.s.arm.inverse([target[0], target[1], target[2]], self.homed)
        };
        match ik {
            Ok(a) => actuator_pos[..3].copy_from_slice(&a),
            Err(IkFailure::Halt(message)) => return Err(MoveError::IllegalMove(message.to_owned())),
            Err(IkFailure::Skip) => return Ok(false),
        }
        sos = 0.0;
        let mut aux_sel: Option<usize> = None;
        let mut aux_count = 0;
        for i in 3..n {
            actuator_pos[i] = target[i] * self.axis_scale[i];
            if auxilliary_move {
                let d = actuator_pos[i] - self.last_milestone_mm[i];
                if d != 0.0 {
                    sos += d * d;
                    aux_count += 1;
                    aux_sel = Some(i);
                }
            }
        }
        if auxilliary_move {
            distance = sos.sqrt();
            if distance < 0.00001 {
                return Ok(false);
            }
        }

        let s = &self.s;
        let mut acceleration = s.default_acceleration;
        let mut isecs = rate / distance;
        if let (true, 1, Some(a)) = (auxilliary_move, aux_count, aux_sel) {
            let actuator_rate = (actuator_pos[a] - self.last_milestone_mm[a]).abs() * isecs;
            if actuator_rate > s.max_rate[a] {
                rate = s.max_rate[a];
            }
            if s.acceleration[a] > 0.0001 {
                acceleration = s.acceleration[a];
            }
        } else {
            for i in 0..n {
                let d = (actuator_pos[i] - self.last_milestone_mm[i]).abs();
                if d == 0.0 {
                    continue;
                }
                let actuator_rate = d * isecs;
                if actuator_rate > s.max_rate[i] {
                    rate *= s.max_rate[i] / actuator_rate;
                    isecs = rate / distance;
                }
                if auxilliary_move || i < 3 {
                    let ma = s.acceleration[i];
                    if ma > 0.0001 {
                        let ca = ((d / distance) * acceleration).abs();
                        if ca > ma {
                            acceleration *= ma / ca;
                        }
                    }
                }
            }
        }

        // Planner::append_block, step part: positions are tracked in whole steps.
        let mut steps = [0_i64; MAX_ACTUATORS];
        let mut backlash = [0_i64; MAX_ACTUATORS];
        let mut has_steps = false;
        let mut bl_sos = 0.0_f32;
        for i in 0..n {
            let target_steps = (actuator_pos[i] * self.s.steps_per_mm[i]).round() as i64;
            let delta = target_steps - self.last_milestone_steps[i];
            let mut extra = 0;
            if delta != 0 {
                self.last_milestone_steps[i] += delta;
                self.last_milestone_mm[i] = actuator_pos[i];
                has_steps = true;
                extra = self.backlash_steps(i, delta);
                if extra > 0 {
                    bl_sos += self.s.backlash_mm[i].powi(2);
                }
            }
            backlash[i] = extra * delta.signum();
            steps[i] = delta + backlash[i];
        }
        if bl_sos > 0.0 {
            // The block is longer by the backlash so its speed stays right (`Planner::append_block`).
            distance += bl_sos.sqrt();
        }
        self.compensated[..n].copy_from_slice(&target[..n]);
        if has_steps {
            let spec = BlockSpec {
                steps,
                backlash,
                millimeters: distance,
                nominal_speed: rate,
                acceleration,
                unit_vec: (!auxilliary_move).then_some(unit_vec),
                tag,
            };
            self.planner.submit(spec, &self.s);
        }
        Ok(true)
    }

    /// `StepperMotor::get_backlash_steps`: on a change of direction (not the first move) the compensation steps,
    /// `lroundf(backlash_mm * steps_per_mm)`, when backlash compensation is on; the direction is always tracked.
    fn backlash_steps(&mut self, i: usize, delta: i64) -> i64 {
        let d = if delta < 0 { 1 } else { 2 };
        let last = self.last_direction[i];
        if d == last {
            return 0;
        }
        self.last_direction[i] = d;
        if last == 0 || !self.s.backlash_enabled {
            return 0;
        }
        (self.s.backlash_mm[i] * self.s.steps_per_mm[i]).round() as i64
    }
}
