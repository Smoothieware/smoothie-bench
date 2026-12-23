//! The move executor (replaces `Conveyor` and `StepTicker`): the queue start rule, block execution on simulated
//! time, and the cutting of blocks into [`MovePiece`]s.
//!
//! A block follows the tick-quantised trapezoid of the planner: accelerate from `initial_rate` to `maximum_rate`
//! until `accelerate_until`, cruise until `decelerate_after`, decelerate to `final_rate` at `total_move_ticks`. It
//! ends, as on the firmware, on the tick after its last step (`ticks`), which is usually a little earlier. Tick times are converted to whole µs (`ticks·10⁶/F`, exact at 200 kHz). The distance
//! of that profile is normalised to 1, so the integer steps handed out (cumulative fraction × block steps,
//! rounded) add up to the block's steps exactly while following the profile's timing. Block time advances at the
//! feed-hold rate `k` (1 without a hold), which is constant within a piece.

use super::hold::HoldMode;
use super::planner::Block;
use super::state::State;
use super::{MotionOutput, MovePiece, MoveTag, MAX_ACTUATORS, MAX_PIECE_US, QUEUE_CAPACITY, QUEUE_DELAY_US};
use bench_wire::moves::shape_of;

/// Block-time profile of a started block (µs and steps/s).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Profile {
    /// Signed steps per actuator.
    pub steps: [i64; MAX_ACTUATORS],
    /// End of acceleration, start of deceleration, end of block (µs of block time).
    pub bounds: [f64; 3],
    /// Entry, cruise and exit rates (steps/s).
    pub rates: [f64; 3],
    /// Profile area at the three bounds.
    areas: [f64; 3],
    /// Nominal rate (steps/s) for the speed ratio.
    pub nominal_rate: f64,
    /// Nominal speed, mm/s.
    pub nominal_speed: f32,
    /// When the firmware's step ticker finishes the block (tick after the last step), µs of block time: a little
    /// before or after `bounds[2]` (see `ticks`).
    end: f64,
    /// Caller tag.
    pub tag: MoveTag,
}

impl Profile {
    /// Profile of `block` at a step ticker frequency of `frequency` Hz.
    #[allow(clippy::manual_midpoint, reason = "trapezoid areas read as (v0 + v1) / 2 · t")]
    pub fn new(block: &Block, frequency: u32) -> Self {
        let us = |ticks: u32| (u64::from(ticks) * 1_000_000 / u64::from(frequency.max(1))) as f64;
        let t = us(block.total_move_ticks).max(1.0);
        let d = us(block.decelerate_after).min(t);
        let a = us(block.accelerate_until).min(d);
        let mut rates =
            [block.initial_rate, block.maximum_rate, block.final_rate].map(|r| f64::from(r.max(0.0)));
        let area = |rates: &[f64; 3]| {
            let da = (rates[0] + rates[1]) / 2.0 * a;
            let dd = da + rates[1] * (d - a);
            [da, dd, dd + (rates[1] + rates[2]) / 2.0 * (t - d)]
        };
        let mut areas = area(&rates);
        if areas[2].is_nan() || areas[2] <= 0.0 {
            rates = [1.0; 3];
            areas = area(&rates);
        }
        let end =
            super::ticks::block_ticks(block, frequency).map_or(t, |ticks| us_of(ticks, frequency)).max(1.0);
        Self {
            steps: block.steps,
            bounds: [a, d, t],
            rates,
            areas,
            nominal_rate: f64::from(block.nominal_rate),
            nominal_speed: block.nominal_speed,
            end,
            tag: block.tag,
        }
    }

    /// Block duration (until the last step), µs.
    pub fn duration(&self) -> f64 {
        self.end
    }

    /// Rate (steps/s) at block time `tau`.
    pub fn rate(&self, tau: f64) -> f64 {
        let [a, d, t] = self.bounds;
        let [vi, vm, vf] = self.rates;
        if tau < a {
            vi + (vm - vi) * tau / a
        } else if tau <= d || t <= d {
            vm
        } else {
            vm + (vf - vm) * (tau - d).min(t - d) / (t - d)
        }
    }

    /// Fraction of the block's distance done at block time `tau`.
    pub fn fraction(&self, tau: f64) -> f64 {
        let [a, d, t] = self.bounds;
        let [vi, vm, vf] = self.rates;
        if tau >= self.end {
            return 1.0;
        }
        let area = if tau <= 0.0 {
            0.0
        } else if tau < a {
            tau * (vi + (vm - vi) * tau / (2.0 * a))
        } else if tau <= d {
            self.areas[0] + vm * (tau - a)
        } else if tau < t {
            let u = tau - d;
            self.areas[1] + u * (vm + (vf - vm) * u / (2.0 * (t - d)))
        } else {
            self.areas[2]
        };
        (area / self.areas[2]).clamp(0.0, 1.0)
    }

    /// First phase bound after `tau`.
    pub fn next_bound(&self, tau: f64) -> f64 {
        self.bounds.iter().copied().find(|b| *b > tau).unwrap_or(self.end).min(self.end)
    }
}

/// `ticks` step ticks in whole µs (`ticks·10⁶/F`, exact at 200 kHz).
#[allow(clippy::cast_precision_loss, reason = "µs of one block fit an f64 exactly")]
fn us_of(ticks: u64, frequency: u32) -> f64 {
    (u128::from(ticks) * 1_000_000 / u128::from(frequency.max(1))) as f64
}

/// The executing block.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Exec {
    /// Its profile.
    pub profile: Profile,
    /// Block time done, µs.
    pub tau: f64,
    /// Steps handed out so far per actuator.
    pub emitted: [i64; MAX_ACTUATORS],
    /// Actuators stopped by `stop_actuators`.
    pub frozen: u8,
    /// Every unstopped actuator is done: the block finishes now.
    pub done_early: bool,
}

/// Where the next piece ends.
struct PieceEnd {
    /// Wall end, µs.
    end_us: u64,
    /// Block time at the end.
    tau: f64,
}

impl State {
    /// When the queued tail block may start (`allow_fetch` rule of `Conveyor::check_queue`).
    fn start_time(&self) -> u64 {
        if self.allow_fetch || self.force || self.planner.queue.len() >= QUEUE_CAPACITY {
            self.clock_us
        } else {
            self.nonempty_since.unwrap_or(self.clock_us) + QUEUE_DELAY_US
        }
    }

    /// End of the next piece of the executing block from the current clock, at most `limit_us`.
    fn piece_end(&self, exec: &Exec, limit_us: u64) -> Option<PieceEnd> {
        let k = self.hold.rate(self.clock_us);
        if k.is_nan() || k <= 0.0 {
            return None;
        }
        let bound = exec.profile.next_bound(exec.tau);
        let mut end_us = limit_us.min(self.clock_us + MAX_PIECE_US);
        if let Some(change) = self.hold.next_change(self.clock_us) {
            end_us = end_us.min(change);
        }
        let reach = self.clock_us as f64 + (bound - exec.tau) / k;
        let reach_us = (reach.ceil() as u64).max(self.clock_us + 1);
        if reach_us <= end_us {
            return Some(PieceEnd { end_us: reach_us, tau: bound });
        }
        let tau = (exec.tau + (end_us - self.clock_us) as f64 * k).min(bound);
        Some(PieceEnd { end_us, tau })
    }

    /// `Motion::next_change_us`.
    pub fn next_change_us(&self, now_us: u64) -> Option<u64> {
        let after = now_us + 1;
        match &self.exec {
            Some(exec) if exec.done_early || exec.tau >= exec.profile.duration() => Some(after),
            Some(exec) => self.piece_end(exec, u64::MAX).map(|p| p.end_us.max(after)),
            None if self.planner.queue.is_empty() => None,
            None => Some(self.start_time().max(after)),
        }
    }

    /// `Motion::advance`.
    pub fn advance(&mut self, until_us: u64, out: &mut Vec<MotionOutput>) {
        if until_us < self.clock_us {
            return;
        }
        loop {
            self.hold.settle(self.clock_us);
            let Some(exec) = self.exec.take() else {
                if self.planner.queue.is_empty() {
                    break;
                }
                let start = self.start_time().max(self.clock_us);
                if start > until_us {
                    break;
                }
                self.clock_us = start;
                self.start_block(out);
                continue;
            };
            if exec.done_early || exec.tau >= exec.profile.duration() {
                self.finish_block(&exec, out);
                continue;
            }
            if self.clock_us >= until_us {
                self.exec = Some(exec);
                break;
            }
            let Some(end) = self.piece_end(&exec, until_us) else {
                // Holding: time passes without motion.
                self.exec = Some(exec);
                break;
            };
            let exec = self.emit_piece(exec, &end, out);
            self.clock_us = end.end_us;
            self.exec = Some(exec);
        }
        self.clock_us = until_us;
    }

    /// Starts the tail block at the current clock.
    fn start_block(&mut self, out: &mut Vec<MotionOutput>) {
        self.allow_fetch = true;
        let frequency = self.s.step_frequency;
        let Some(block) = self.planner.queue.front_mut() else { return };
        block.is_ticking = true;
        block.recalculate_flag = false;
        let profile = Profile::new(block, frequency);
        out.push(MotionOutput::BlockStarted { at_us: self.clock_us, tag: profile.tag });
        if self.hold.mode == HoldMode::Requested {
            self.hold.begin(self.clock_us, profile.nominal_speed, self.s.default_acceleration);
        }
        let done_early = profile.steps.iter().all(|s| *s == 0);
        self.exec = Some(Exec { profile, tau: 0.0, emitted: [0; MAX_ACTUATORS], frozen: 0, done_early });
    }

    /// Finishes the executing block: frees its slot, commits or plans waiting blocks.
    fn finish_block(&mut self, exec: &Exec, out: &mut Vec<MotionOutput>) {
        out.push(MotionOutput::BlockFinished { at_us: self.clock_us, tag: exec.profile.tag });
        if let Some(block) = self.planner.queue.pop_front() {
            // The motor made the backlash steps but the position counter must not keep them.
            for (count, extra) in self.executed_steps.iter_mut().zip(block.backlash) {
                *count -= extra;
            }
        }
        self.planner.refill(&self.s);
        if self.planner.queue.is_empty() {
            self.allow_fetch = false;
            self.force = false;
            self.nonempty_since = None;
        }
    }

    /// Emits the piece from the current clock to `end` and returns the updated block.
    #[allow(clippy::needless_range_loop, reason = "one index over several per-actuator arrays")]
    fn emit_piece(&mut self, mut exec: Exec, end: &PieceEnd, out: &mut Vec<MotionOutput>) -> Exec {
        let k = self.hold.rate(self.clock_us);
        let profile = &exec.profile;
        let fraction = if end.tau >= profile.duration() { 1.0 } else { profile.fraction(end.tau) };
        let mut deltas = [0_i32; MAX_ACTUATORS];
        let mut continuing_feed = 0;
        for i in 0..MAX_ACTUATORS {
            if exec.frozen & (1 << i) != 0 {
                continue;
            }
            let total = profile.steps[i];
            let target = (fraction * total.unsigned_abs() as f64).round() as i64 * total.signum();
            let delta = target - exec.emitted[i];
            if delta == 0 && total > 0 && self.s.is_extruder[i] {
                continuing_feed |= 1 << i;
            }
            exec.emitted[i] = target;
            self.executed_steps[i] += delta;
            self.raw_steps[i] += delta;
            deltas[i] = i32::try_from(delta).unwrap_or(if delta < 0 { i32::MIN } else { i32::MAX });
        }
        let v0 = profile.rate(exec.tau) * k;
        let v1 = profile.rate(end.tau) * k;
        let ratio = |v: f64| {
            if profile.nominal_rate > 0.0 {
                (v / profile.nominal_rate).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        };
        out.push(MotionOutput::Piece {
            start_us: self.clock_us,
            piece: MovePiece {
                continuing_feed,
                duration_us: u32::try_from(end.end_us - self.clock_us).unwrap_or(u32::MAX),
                shape: shape_of(v0, v1),
                deltas,
            },
            tag: profile.tag,
            speed_ratio: (ratio(v0), ratio(v1)),
        });
        exec.tau = end.tau;
        exec
    }

    /// `Motion::stop_actuators`.
    pub fn stop_actuators(&mut self, mask: u8) {
        let n = self.s.n;
        let stopped = |i: usize| i < n && mask & (1 << i) != 0;
        let skip = usize::from(self.exec.is_some());
        for block in self.planner.queue.iter_mut().skip(skip).chain(self.planner.staged.iter_mut()) {
            for i in (0..n).filter(|i| stopped(*i)) {
                block.steps[i] = 0;
            }
        }
        for spec in &mut self.planner.pending {
            for i in (0..n).filter(|i| stopped(*i)) {
                spec.steps[i] = 0;
            }
        }
        if let Some(exec) = &mut self.exec {
            for i in (0..n).filter(|i| stopped(*i)) {
                exec.frozen |= 1 << i;
            }
            exec.done_early = (0..MAX_ACTUATORS)
                .all(|i| exec.frozen & (1 << i) != 0 || exec.emitted[i] == exec.profile.steps[i]);
        }
    }

    /// `Motion::stop_now`: halt.
    pub fn stop_now(&mut self) {
        self.planner.clear();
        self.exec = None;
        self.allow_fetch = false;
        self.force = false;
        self.nonempty_since = None;
        self.hold.mode = HoldMode::Off;
        self.reset_position_from_current_actuator_position();
    }

    /// `Motion::set_feed_hold`.
    pub fn set_feed_hold(&mut self, hold: bool) {
        self.hold.settle(self.clock_us);
        if hold {
            if self.hold.active() {
                return;
            }
            match &self.exec {
                Some(exec) => {
                    let fr = if exec.profile.nominal_speed > 0.0 {
                        exec.profile.nominal_speed
                    } else {
                        self.s.default_feed_rate / 60.0
                    };
                    self.hold.begin(self.clock_us, fr, self.s.default_acceleration);
                }
                None => self.hold.mode = HoldMode::Requested,
            }
        } else {
            self.hold.release(self.clock_us);
        }
    }
}
