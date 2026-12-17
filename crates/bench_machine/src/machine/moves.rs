//! Whole-move pieces from a fast board (plan 31): a piece is played in pose samples no further apart than
//! `move_sense_units` of actuator travel and `move_sample_us` of time, each sample moving every actuator by its
//! whole number of steps at once (the same travel stops, extruder feed and counters as single steps).
use super::Machine;
use bench_ingest::event::MovePiece;
use bench_types::{ActuatorId, SimTime};
use smallvec::SmallVec;

/// Upper bound of pose samples in one piece (a 100 m move at the default 0.5 mm spacing).
const MAX_SAMPLES: f64 = 200_000.0;

impl Machine {
    pub(super) fn apply_move(&mut self, b: usize, piece: &MovePiece, start: SimTime) {
        if self.segmenter.options() != &self.options.whole_move_segmentation {
            self.segmenter.set_options(self.options.whole_move_segmentation.clone());
        }
        if !self.state.boards[b].inputs_checked {
            self.check_inputs_read(b);
        }
        // (binding, total steps, steps applied so far)
        let mut moving: SmallVec<[(usize, i64, i64); 6]> = SmallVec::new();
        let mut travel = 0.0f64;
        for (slot, delta) in (0u8..).zip(piece.deltas) {
            if delta == 0 {
                continue;
            }
            match self.binding_index(b, ActuatorId(slot)) {
                Some(index) => {
                    let per_unit = self.state.actuators[index].steps_per_unit.abs().max(1e-9);
                    travel = travel.max(f64::from(delta.unsigned_abs()) / per_unit);
                    moving.push((index, i64::from(delta), 0));
                }
                None => self.state.boards[b].unbound_steps += u64::from(delta.unsigned_abs()),
            }
        }
        let duration = u64::from(piece.duration_us.max(1));
        let by_distance = (travel / self.options.move_sense_units.max(1e-6)).ceil();
        let by_time = (duration as f64 / self.options.move_sample_us.max(1) as f64).ceil();
        let samples = by_distance.max(by_time).clamp(1.0, MAX_SAMPLES) as u64;
        for k in 1..=samples {
            let tau = k as f64 / samples as f64;
            let fraction = piece.fraction(tau);
            let time = SimTime(start.0 + (duration * k) / samples);
            self.state.time = time;
            for entry in &mut moving {
                let target = if k == samples { entry.1 } else { (fraction * entry.1 as f64).round() as i64 };
                let count = target - entry.2;
                if count != 0 {
                    entry.2 = target;
                    self.bulk_step(b, entry.0, count, time);
                }
            }
            self.refresh_pose();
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
