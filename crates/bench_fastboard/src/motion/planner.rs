//! The Smoothie planner (`Planner.cpp`): junction deviation, the reverse/forward lookahead passes and the
//! tick-quantised trapezoid, ported literally in `f32` with the firmware's quirks (the reverse pass never reaches
//! the tail block; a ticking block is never changed).
//!
//! Queue model (`PlannerQueue`): up to [`QUEUE_CAPACITY`] committed blocks, the oldest first (it may be executing),
//! plus at most one *staged* head block: the firmware plans the next block (junction + recalculate) before it
//! stalls in `append_block` waiting for a free slot. Blocks behind the staged head wait unplanned in `pending`
//! (the firmware has not computed them yet because its command thread is stalled).

use super::config::Settings;
use super::{MoveTag, MAX_ACTUATORS, QUEUE_CAPACITY};
use std::collections::VecDeque;

/// A block whose Robot-level part is done (steps, distance, rate and acceleration limits) but which is not
/// planned yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BlockSpec {
    /// Signed steps per actuator (backlash steps included).
    pub steps: [i64; MAX_ACTUATORS],
    /// Signed backlash compensation steps inside `steps` (`Block::backlash_steps`).
    pub backlash: [i64; MAX_ACTUATORS],
    /// Distance, mm (XYZ length, or the aux distance of an aux-only move).
    pub millimeters: f32,
    /// Nominal speed, mm/s.
    pub nominal_speed: f32,
    /// Acceleration, mm/s².
    pub acceleration: f32,
    /// Unit vector of an XYZ move; `None` for an aux-only move (no junction speed).
    pub unit_vec: Option<[f32; 3]>,
    /// Caller tag.
    pub tag: MoveTag,
}

/// A planned block (`Block.h`), speeds in mm/s, rates in steps/s, times in step ticks.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware Block flags")]
pub(super) struct Block {
    /// Signed steps per actuator (backlash steps included).
    pub steps: [i64; MAX_ACTUATORS],
    /// Signed backlash steps: taken off the step counters when the block ends (`StepTicker`).
    pub backlash: [i64; MAX_ACTUATORS],
    /// `steps_event_count`: the largest step count.
    pub steps_event_count: u32,
    /// Distance, mm.
    pub millimeters: f32,
    /// Nominal speed, mm/s.
    pub nominal_speed: f32,
    /// Nominal rate, steps/s of the leading actuator.
    pub nominal_rate: f32,
    /// Acceleration, mm/s².
    pub acceleration: f32,
    /// X, Y or Z has steps.
    pub primary_axis: bool,
    /// Junction speed limit.
    pub max_entry_speed: f32,
    /// Planned entry speed.
    pub entry_speed: f32,
    /// Exit speed of the last trapezoid computation.
    pub exit_speed: f32,
    /// The block reaches nominal speed whatever its entry and exit speeds.
    pub nominal_length_flag: bool,
    /// The reverse pass must still look at this block.
    pub recalculate_flag: bool,
    /// The block is executing (never re-planned).
    pub is_ticking: bool,
    /// Entry rate, steps/s.
    pub initial_rate: f32,
    /// Peak rate, steps/s.
    pub maximum_rate: f32,
    /// Exit rate, steps/s.
    pub final_rate: f32,
    /// End of the acceleration phase, ticks.
    pub accelerate_until: u32,
    /// Start of the deceleration phase, ticks.
    pub decelerate_after: u32,
    /// Block duration, ticks.
    pub total_move_ticks: u32,
    /// Caller tag.
    pub tag: MoveTag,
}

/// `max_allowable_speed(acceleration, target_velocity, distance)`.
pub(super) fn max_allowable_speed(acceleration: f32, target_velocity: f32, distance: f32) -> f32 {
    (target_velocity * target_velocity - 2.0 * acceleration * distance).sqrt()
}

/// The planner queue and lookahead.
#[derive(Debug, Clone, Default)]
pub(super) struct Planner {
    /// Committed blocks, oldest (tail, possibly ticking) first.
    pub queue: VecDeque<Block>,
    /// The planned head block waiting for a free slot.
    pub staged: Option<Block>,
    /// Unplanned blocks behind the staged head.
    pub pending: VecDeque<BlockSpec>,
    /// Unit vector of the previous planned block (zero after an aux move).
    previous_unit_vec: [f32; 3],
}

impl Planner {
    /// Blocks computed but not committed: the staged head plus the unplanned ones.
    pub fn pending_count(&self) -> usize {
        usize::from(self.staged.is_some()) + self.pending.len()
    }

    /// Drops every queued, staged and pending block (halt).
    pub fn clear(&mut self) {
        self.queue.clear();
        self.staged = None;
        self.pending.clear();
    }

    /// Hands a block to the planner: planned now when nothing waits before it, else kept pending.
    pub fn submit(&mut self, spec: BlockSpec, settings: &Settings) {
        if self.staged.is_some() || !self.pending.is_empty() {
            self.pending.push_back(spec);
        } else {
            self.plan_head(spec, settings);
        }
    }

    /// After the tail block finished: commits the staged head and plans pending blocks while there is room.
    pub fn refill(&mut self, settings: &Settings) {
        if self.queue.len() < QUEUE_CAPACITY {
            if let Some(block) = self.staged.take() {
                self.queue.push_back(block);
            }
        }
        while self.staged.is_none() {
            let Some(spec) = self.pending.pop_front() else { break };
            self.plan_head(spec, settings);
        }
    }

    /// `Planner::append_block` from the junction computation on: plans `spec` as the head block, then commits it
    /// or stages it when the queue is full.
    fn plan_head(&mut self, spec: BlockSpec, s: &Settings) {
        let steps_event_count = spec.steps.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0) as u32;
        let mut junction_deviation = s.junction_deviation;
        let mut primary_axis = true;
        if spec.steps[0] == 0 && spec.steps[1] == 0 {
            if spec.steps[2] != 0 {
                if s.z_junction_deviation >= 0.0 {
                    junction_deviation = s.z_junction_deviation;
                }
            } else {
                primary_axis = false;
            }
        }
        let distance = spec.millimeters;
        let (nominal_speed, nominal_rate) = if distance > 0.0 {
            (spec.nominal_speed, steps_event_count as f32 * spec.nominal_speed / distance)
        } else {
            (0.0, 0.0)
        };
        let acceleration = spec.acceleration;

        let mut vmax_junction = s.minimum_planner_speed;
        if let (Some(unit_vec), Some(prev)) = (spec.unit_vec, self.queue.back()) {
            let previous_nominal_speed = if prev.primary_axis { prev.nominal_speed } else { 0.0 };
            if junction_deviation > 0.0 && previous_nominal_speed > 0.0 {
                let p = self.previous_unit_vec;
                let cos_theta = -p[0] * unit_vec[0] - p[1] * unit_vec[1] - p[2] * unit_vec[2];
                if cos_theta <= 0.9999 {
                    vmax_junction = previous_nominal_speed.min(nominal_speed);
                    if cos_theta >= -0.9999 {
                        let sin_theta_d2 = (0.5 * (1.0 - cos_theta)).sqrt();
                        vmax_junction = vmax_junction.min(
                            (acceleration * junction_deviation * sin_theta_d2 / (1.0 - sin_theta_d2)).sqrt(),
                        );
                    }
                }
            }
        }
        let v_allowable = max_allowable_speed(-acceleration, s.minimum_planner_speed, distance);
        let block = Block {
            steps: spec.steps,
            backlash: spec.backlash,
            steps_event_count,
            millimeters: distance,
            nominal_speed,
            nominal_rate,
            acceleration,
            primary_axis,
            max_entry_speed: vmax_junction,
            entry_speed: vmax_junction.min(v_allowable),
            exit_speed: 0.0,
            nominal_length_flag: nominal_speed <= v_allowable,
            recalculate_flag: true,
            is_ticking: false,
            initial_rate: 0.0,
            maximum_rate: 0.0,
            final_rate: 0.0,
            accelerate_until: 0,
            decelerate_after: 0,
            total_move_ticks: 0,
            tag: spec.tag,
        };
        self.previous_unit_vec = spec.unit_vec.unwrap_or([0.0; 3]);

        // The head takes part in recalculate() while it is not committed yet.
        self.queue.push_back(block);
        recalculate(self.queue.make_contiguous(), s);
        if self.queue.len() > QUEUE_CAPACITY {
            self.staged = self.queue.pop_back();
        }
    }
}

/// `Planner::recalculate` over `blocks`: index 0 is the tail, the last index the new head block.
pub(super) fn recalculate(blocks: &mut [Block], s: &Settings) {
    let head = blocks.len() - 1;
    let mps = s.minimum_planner_speed;
    let mut current = head;
    if head > 0 {
        let mut entry_speed = mps;
        while current != 0 && blocks[current].recalculate_flag {
            entry_speed = reverse_pass(&mut blocks[current], entry_speed);
            current -= 1;
        }
        let mut exit_speed = max_exit_speed(&blocks[current]);
        while current != head {
            let previous = current;
            current += 1;
            exit_speed = forward_pass(&mut blocks[current], exit_speed);
            let next_entry = blocks[current].entry_speed;
            let entry = blocks[previous].entry_speed;
            calculate_trapezoid(&mut blocks[previous], entry, next_entry, s.frequency());
        }
    }
    let entry = blocks[current].entry_speed;
    calculate_trapezoid(&mut blocks[current], entry, mps, s.frequency());
}

/// `Planner::reverse_pass`.
#[allow(clippy::float_cmp, reason = "the firmware compares entry and max entry speeds exactly")]
fn reverse_pass(block: &mut Block, exit_speed: f32) -> f32 {
    if block.entry_speed != block.max_entry_speed {
        if !block.nominal_length_flag && block.max_entry_speed > exit_speed {
            let max_entry_speed = max_allowable_speed(-block.acceleration, exit_speed, block.millimeters);
            block.entry_speed = max_entry_speed.min(block.max_entry_speed);
            return block.entry_speed;
        }
        block.entry_speed = block.max_entry_speed;
    }
    block.entry_speed
}

/// `Planner::forward_pass`.
fn forward_pass(block: &mut Block, prev_max_exit_speed: f32) -> f32 {
    let mut prev = prev_max_exit_speed;
    if prev > block.nominal_speed {
        prev = block.nominal_speed;
    }
    if prev > block.max_entry_speed {
        prev = block.max_entry_speed;
    }
    if prev <= block.entry_speed {
        block.entry_speed = prev;
        block.recalculate_flag = false;
    }
    max_exit_speed(block)
}

/// `Planner::max_exit_speed`.
fn max_exit_speed(block: &Block) -> f32 {
    if block.is_ticking {
        return block.exit_speed;
    }
    if block.nominal_length_flag {
        return block.nominal_speed;
    }
    max_allowable_speed(-block.acceleration, block.entry_speed, block.millimeters).min(block.nominal_speed)
}

/// `Planner::calculate_trapezoid`: rates in steps/s, phase times floored to ticks of `1/frequency` s.
#[allow(clippy::manual_midpoint, reason = "firmware operation order")]
pub(super) fn calculate_trapezoid(block: &mut Block, entryspeed: f32, exitspeed: f32, frequency: f32) {
    if block.is_ticking {
        return;
    }
    let sec = block.steps_event_count as f32;
    let initial_rate = block.nominal_rate * (entryspeed / block.nominal_speed);
    let final_rate = block.nominal_rate * (exitspeed / block.nominal_speed);
    let acceleration_per_second = (block.acceleration * sec) / block.millimeters;
    let maximum_possible_rate = ((sec * acceleration_per_second)
        + ((initial_rate * initial_rate + final_rate * final_rate) / 2.0))
        .sqrt();
    let maximum_rate = maximum_possible_rate.min(block.nominal_rate);
    let time_to_accelerate = (maximum_rate - initial_rate) / acceleration_per_second;
    let time_to_decelerate = (final_rate - maximum_rate) / -acceleration_per_second;
    let mut plateau_time = 0.0;
    if maximum_possible_rate > block.nominal_rate {
        let acceleration_distance = ((initial_rate + maximum_rate) / 2.0) * time_to_accelerate;
        let deceleration_distance = ((maximum_rate + final_rate) / 2.0) * time_to_decelerate;
        let plateau_distance = sec - acceleration_distance - deceleration_distance;
        plateau_time = plateau_distance / maximum_rate;
    }
    let total_move_time = time_to_accelerate + time_to_decelerate + plateau_time;
    // `uint32_t x = floorf(...)`: a negative value (float noise) becomes 0 here (saturating cast).
    let acceleration_ticks = (time_to_accelerate * frequency).floor() as u32;
    let mut deceleration_ticks = (time_to_decelerate * frequency).floor() as u32;
    let total_move_ticks = (total_move_time * frequency).floor() as u32;
    if deceleration_ticks > total_move_ticks {
        deceleration_ticks = total_move_ticks;
    }
    block.accelerate_until = acceleration_ticks;
    block.decelerate_after = total_move_ticks - deceleration_ticks;
    block.total_move_ticks = total_move_ticks;
    block.initial_rate = initial_rate;
    block.maximum_rate = maximum_rate;
    block.final_rate = final_rate;
    block.exit_speed = exitspeed;
}
