//! Whole-move pieces from a fast board (plan 31): a piece is played in pose samples no further apart than
//! `move_sense_units` of actuator travel and `move_sample_us` of time, each sample moving every actuator by its
//! whole number of steps at once (the same travel stops, extruder feed and counters as single steps).
use super::Machine;
use crate::segmenter::SegmentToolState;
use bench_ingest::event::MovePiece;
use bench_types::{ActuatorId, SimTime};
use smallvec::SmallVec;

/// Upper bound of pose samples in one piece (a 100 m move at the default 0.5 mm spacing).
const MAX_SAMPLES: f64 = 200_000.0;

/// Samples are equally spaced in time. Bound their distance using the faster end
/// of the constant-acceleration phase. A whole phase within one interval needs
/// no subdivision regardless of its speed profile.
fn distance_samples(travel: f64, spacing: f64, shape: f32) -> f64 {
    let intervals = travel / spacing.max(1e-6);
    if intervals <= 1.0 {
        return 1.0;
    }
    let peak_relative_speed = 1.0 + (f64::from(shape) - 1.0).abs();
    (intervals * peak_relative_speed).ceil()
}

/// A long sweep must not bridge spindle spin-up, coast-down or a second active process.
fn settled_mill(tool: &SegmentToolState, start: SimTime) -> bool {
    let spindle = tool.spindle;
    spindle.target_rpm > 0.0
        && tool.laser_power == 0.0
        && tool.pen_down != Some(true)
        && (spindle.rpm_at(start) - spindle.target_rpm).abs() <= spindle.target_rpm * 1e-5
}

impl Machine {
    pub(super) fn apply_move(&mut self, b: usize, piece: &MovePiece, start: SimTime) {
        if !self.state.boards[b].inputs_checked {
            self.check_inputs_read(b);
        }
        // (binding, total steps, steps applied so far)
        let mut moving: SmallVec<[(usize, i64, i64); 6]> = SmallVec::new();
        let mut feeding: SmallVec<[usize; 2]> = SmallVec::new();
        let mut travel = 0.0f64;
        for (slot, delta) in (0u8..).zip(piece.deltas) {
            if delta == 0 && piece.continuing_feed & (1 << slot) == 0 {
                continue;
            }
            match self.binding_index(b, ActuatorId(slot)) {
                Some(index) => {
                    if delta >= 0 && self.def.actuators[index].direction_sign > 0 {
                        if let Some(peripheral) = self.extruder_of[index] {
                            feeding.push(peripheral);
                        }
                    }
                    if delta == 0 {
                        continue;
                    }
                    let per_unit = self.state.actuators[index].steps_per_unit.abs().max(1e-9);
                    travel = travel.max(f64::from(delta.unsigned_abs()) / per_unit);
                    moving.push((index, i64::from(delta), 0));
                }
                None => self.state.boards[b].unbound_steps += u64::from(delta.unsigned_abs()),
            }
        }
        // Longer beads average whole filament pulses. Longer settled cuts avoid overlapping
        // sweeps. Both keep the same pose sampling, corner, length and dwell bounds.
        let tool = self.segmenter.tool_state();
        let mut bounds = self.options.whole_move_segmentation.clone();
        if !feeding.is_empty()
            && tool.laser_power == 0.0
            && tool.spindle.target_rpm == 0.0
            && tool.pen_down != Some(true)
        {
            bounds.max_segment_us = self.options.whole_feed_segment_us;
        } else if feeding.is_empty()
            && moving.iter().all(|&(i, _, _)| self.extruder_of[i].is_none())
            && settled_mill(tool, start)
        {
            bounds.max_segment_us = self.options.whole_mill_segment_us;
        }
        if self.segmenter.options() != &bounds {
            self.segmenter.set_options(bounds);
        }
        let duration = u64::from(piece.duration_us.max(1));
        let by_distance = distance_samples(travel, self.options.move_sense_units, piece.shape);
        let by_time = (duration as f64 / self.options.move_sample_us.max(1) as f64).ceil();
        let samples = by_distance.max(by_time).clamp(1.0, MAX_SAMPLES) as u64;
        // The drawbar limit precedes steps at the same microsecond. Sample
        // every preceding step before resolving ownership, even for a move
        // short enough to fit inside one ordinary pose interval.
        let mut before_limit = self.atc.stroke
            .and_then(|stroke| stroke.end().0.checked_sub(start.0))
            .filter(|&dt| dt > 1 && dt <= duration)
            .map(|dt| dt - 1);
        let mut k = 1;
        while k <= samples {
            let regular = duration * k / samples;
            let (elapsed, tau) = if let Some(dt) = before_limit.filter(|&dt| dt < regular) {
                before_limit = None;
                (dt, dt as f64 / duration as f64)
            } else {
                if before_limit == Some(regular) {
                    before_limit = None;
                }
                let tau = k as f64 / samples as f64;
                k += 1;
                (regular, tau)
            };
            let fraction = piece.fraction(tau);
            let time = SimTime(start.0.saturating_add(elapsed));
            self.advance_changer(time);
            self.state.time = time;
            for entry in &mut moving {
                let target = if elapsed == duration { entry.1 } else { (fraction * entry.1 as f64).round() as i64 };
                let count = target - entry.2;
                if count != 0 {
                    entry.2 = target;
                    self.bulk_step(b, entry.0, count, time);
                }
            }
            self.refresh_pose_with_feed(&feeding);
        }
    }

    /// `count` steps of one bound actuator at once (sign = direction).
    fn bulk_step(&mut self, b: usize, index: usize, count: i64, time: SimTime) {
        let magnitude = count.unsigned_abs();
        self.state.boards[b].steps_since_check += magnitude;
        let before = self.state.actuators[index].position;
        {
            let a = &mut self.state.actuators[index];
            a.last_direction_forward = count > 0;
            a.steps += count;
            if count > 0 {
                a.step_total_forward += magnitude;
            } else {
                a.step_total_backward += magnitude;
            }
        }
        self.update_position(index);
        if let Some(extruder) = self.extruder_of[index] {
            let delta = self.state.actuators[index].position - before;
            self.feed_extruder(extruder, delta, time);
        } else {
            self.constrain_pulse(index, before);
            self.pose_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_cuts_require_a_settled_spindle_and_no_other_active_tool() {
        let mut tool = SegmentToolState::default();
        let late = SimTime(2_000_000);
        assert!(!settled_mill(&tool, late));
        tool.spindle.target_rpm = 12_000.0;
        tool.spindle.tau_us = 100_000.0;
        assert!(!settled_mill(&tool, SimTime(300_000)));
        assert!(settled_mill(&tool, late));
        tool.laser_power = 1.0;
        assert!(!settled_mill(&tool, late));
        tool.laser_power = 0.0;
        tool.pen_down = Some(true);
        assert!(!settled_mill(&tool, late));
        tool.pen_down = None;
        tool.spindle.reference_rpm = 12_000.0;
        tool.spindle.target_rpm = 0.0;
        assert!(!settled_mill(&tool, late));
    }

    #[test]
    fn fast_phase_samples_bound_distance_at_both_ends() {
        for shape in [0.0, 0.5, 1.0, 1.5, 2.0] {
            let piece = MovePiece { continuing_feed: 0, shape, duration_us: 1000, deltas: [0; 6] };
            let samples = distance_samples(10.0, 0.5, shape) as u32;
            let mut last = 0.0;
            for k in 1..=samples {
                let position = 10.0 * piece.fraction(f64::from(k) / f64::from(samples));
                assert!(position - last <= 0.5 + 1e-12);
                last = position;
            }
            assert_eq!(last, 10.0);
            assert_eq!(distance_samples(0.5, 0.5, shape), 1.0);
        }
        assert_eq!(distance_samples(10.0, 0.5, 1.0), 20.0);
    }
}
