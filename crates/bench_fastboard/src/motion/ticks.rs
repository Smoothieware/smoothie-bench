//! When a block really ends on the firmware: `StepTicker::step_tick` finishes a block on the tick after which no
//! motor has steps left, not at `total_move_ticks`. Each motor accumulates a 2.62 fixed-point rate
//! (`Planner::prepare`) into a counter and steps when the counter reaches 1.0; the rate changes by a constant per
//! tick inside each trapezoid phase, and a rate that falls to zero or below forces one step per tick.
//!
//! Simulating every tick would cost one iteration per 5 µs of motion. Here each motor's rate is described as a few
//! constant-acceleration tick segments, and the tick of its last step is found by a binary search on the exact
//! (128-bit) counter sum, so the result is tick-exact at a cost of a few dozen operations per motor.

use super::planner::Block;
use super::MAX_ACTUATORS;

/// `STEPTICKER_FPSCALE` (2.62 fixed point).
const FPSCALE: i64 = 1 << 62;
/// Upper bound on a segment's length when the block never forces completion (constant rate), ticks.
const MAX_TICKS: i128 = 1 << 40;

/// A run of ticks `start..end` where the rate used at tick `start + n` is `rate + accel·n`.
#[derive(Debug, Clone, Copy)]
struct Segment {
    start: i128,
    end: i128,
    rate: i128,
    accel: i128,
}

/// Fixed-point tick data of one motor (`Block::tick_info` after `Planner::prepare`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TickInfo {
    rate: i64,
    acceleration_change: i64,
    deceleration_change: i64,
    plateau_rate: i64,
}

/// `Planner::prepare` for one motor with `steps` steps.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "firmware casts")]
fn tick_info(block: &Block, steps: u32, frequency: u32) -> TickInfo {
    let f32_frequency = frequency as f32;
    let f64_frequency = f64::from(f32_frequency);
    let acceleration_ticks = block.accelerate_until;
    let deceleration_ticks = block.total_move_ticks - block.decelerate_after;
    let acceleration_time = acceleration_ticks as f32 / f32_frequency;
    let deceleration_time = deceleration_ticks as f32 / f32_frequency;
    let acceleration_in_steps = if acceleration_time > 0.0 {
        (block.maximum_rate - block.initial_rate) / acceleration_time
    } else {
        0.0
    };
    let deceleration_in_steps = if deceleration_time > 0.0 {
        (block.maximum_rate - block.final_rate) / deceleration_time
    } else {
        0.0
    };
    let fp_scale = FPSCALE as f64 / f64_frequency.powi(2);
    let acceleration_per_tick = f64::from(acceleration_in_steps) * fp_scale;
    let deceleration_per_tick = f64::from(deceleration_in_steps) * fp_scale;
    let inv = 1.0_f32 / block.steps_event_count as f32;
    let aratio = inv * steps as f32;
    let rate =
        ((f64::from(block.initial_rate) * f64::from(aratio)) / f64_frequency * FPSCALE as f64).round() as i64;
    let acceleration_change = if block.accelerate_until != 0 {
        acceleration_per_tick
    } else if block.decelerate_after == 0 {
        -deceleration_per_tick
    } else {
        0.0
    };
    TickInfo {
        rate,
        acceleration_change: (acceleration_change * f64::from(aratio)).round() as i64,
        deceleration_change: -((deceleration_per_tick * f64::from(aratio)).round() as i64),
        // `float` arithmetic in the firmware: `maximum_rate * aratio / F * FPSCALE` rounded as a float.
        plateau_rate: (((block.maximum_rate * aratio) / f32_frequency) * FPSCALE as f32).round() as i64,
    }
}

/// The rate segments `step_tick` produces for `info` (event handling at `accelerate_until` and
/// `decelerate_after` exactly as the firmware's `next_accel_event` logic).
fn segments(block: &Block, info: TickInfo) -> Vec<Segment> {
    let a = i128::from(block.accelerate_until);
    let d = i128::from(block.decelerate_after);
    let t = i128::from(block.total_move_ticks);
    let rate = i128::from(info.rate);
    let acc = i128::from(info.acceleration_change);
    let dec = i128::from(info.deceleration_change);
    let plateau = i128::from(info.plateau_rate);
    let open = MAX_TICKS;
    if a > 0 {
        let accelerating = Segment { start: 0, end: a, rate: rate + acc, accel: acc };
        let at_a = rate + acc * (a + 1);
        if d < t && a != d {
            vec![
                accelerating,
                Segment { start: a, end: d + 1, rate: plateau, accel: 0 },
                Segment { start: d + 1, end: open, rate: plateau + dec, accel: dec },
            ]
        } else if a == d {
            vec![
                accelerating,
                Segment { start: a, end: a + 1, rate: at_a, accel: 0 },
                Segment { start: a + 1, end: open, rate: at_a + dec, accel: dec },
            ]
        } else {
            vec![accelerating, Segment { start: a, end: open, rate: at_a, accel: 0 }]
        }
    } else if d == 0 {
        vec![Segment { start: 0, end: open, rate: rate + acc, accel: acc }]
    } else if d != t {
        vec![
            Segment { start: 0, end: d + 1, rate, accel: 0 },
            Segment { start: d + 1, end: open, rate: rate + dec, accel: dec },
        ]
    } else {
        vec![Segment { start: 0, end: open, rate, accel: 0 }]
    }
}

/// Tick (from 0) of the last step of a motor with `steps` steps, or `None` if the rate overtakes one step per
/// tick (the caller falls back to the planned duration).
fn last_step_tick(segments: &[Segment], steps: u32) -> Option<i128> {
    let fp = i128::from(FPSCALE);
    let goal = i128::from(steps) * fp;
    let mut counter: i128 = 0;
    for seg in segments {
        // Ticks of this segment before the rate reaches zero (forced completion from then on).
        let mut normal = seg.end - seg.start;
        if seg.rate <= 0 {
            normal = 0;
        } else if seg.accel < 0 {
            normal = normal.min((seg.rate + (-seg.accel) - 1) / -seg.accel);
        }
        let sum = |n: i128| n * seg.rate + seg.accel * n * (n - 1) / 2;
        let peak = seg.rate.max(seg.rate + seg.accel * (normal - 1).max(0));
        if peak >= fp {
            return None;
        }
        if normal > 0 && counter + sum(normal) >= goal {
            let (mut lo, mut hi) = (1, normal);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if counter + sum(mid) >= goal {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            return Some(seg.start + lo - 1);
        }
        counter += sum(normal);
        if normal < seg.end - seg.start {
            // Forced: one step per tick from the first tick whose rate is ≤ 0 (the leftover counter is dropped).
            let done = counter / fp;
            return Some(seg.start + normal + (i128::from(steps) - done) - 1);
        }
    }
    None
}

/// Ticks the firmware spends on `block` (last step tick + 1), or `None` when the closed form does not apply.
pub(super) fn block_ticks(block: &Block, frequency: u32) -> Option<u64> {
    let mut last: Option<i128> = None;
    for steps in block.steps.iter().take(MAX_ACTUATORS).map(|s| s.unsigned_abs()) {
        if steps == 0 {
            continue;
        }
        let steps = u32::try_from(steps).ok()?;
        let info = tick_info(block, steps, frequency);
        let tick = last_step_tick(&segments(block, info), steps)?;
        last = Some(last.map_or(tick, |l| l.max(tick)));
    }
    last.and_then(|l| u64::try_from(l + 1).ok())
}

#[cfg(test)]
#[path = "tests/ticks_tests.rs"]
mod tests;
