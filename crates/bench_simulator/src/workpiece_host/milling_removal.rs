//! Published milling removal belongs to the attached stock, not to the lifetime of the milling processes.
use bench_processes::process::MillingReading;
use bench_processes::Dispatcher;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct MillingRemoval {
    pub(super) total_mm3: f64,
    pub(super) tip_part_mm: Option<[f64; 3]>,
    previous: BTreeMap<usize, f64>,
}

impl MillingRemoval {
    pub(super) fn baseline(dispatcher: &Dispatcher) -> Self {
        let mut tracker = Self::default();
        tracker.rebase(dispatcher);
        tracker
    }

    pub(super) fn rebase(&mut self, dispatcher: &Dispatcher) {
        self.previous.clear();
        self.observe(dispatcher);
    }

    pub(super) fn observe(&mut self, dispatcher: &Dispatcher) {
        self.observe_readings(dispatcher.milling_readings());
    }

    fn observe_readings(&mut self, readings: impl IntoIterator<Item = (usize, MillingReading)>) {
        let previous = std::mem::take(&mut self.previous);
        let mut last_time = None;
        for (id, reading) in readings {
            if !reading.removed_mm3.is_finite() || reading.removed_mm3 < 0.0 {
                continue;
            }
            self.previous.insert(id, reading.removed_mm3);
            let Some(before) = previous.get(&id) else { continue };
            let delta = reading.removed_mm3 - before;
            if delta <= 0.0 {
                continue;
            }
            self.total_mm3 += delta;
            if last_time.is_none_or(|last| reading.time.0 >= last) {
                last_time = Some(reading.time.0);
                self.tip_part_mm = reading.tip_part_mm.filter(|tip| tip.iter().all(|value| value.is_finite()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_types::SimTime;

    fn reading(id: usize, total: f64) -> (usize, MillingReading) {
        (id, MillingReading { removed_mm3: total, time: SimTime(1), tip_part_mm: Some([10.0, 0.0, 0.0]) })
    }

    #[test]
    fn only_deltas_of_attached_processes_survive_resets_and_disappearance() {
        let mut tracker = MillingRemoval::default();
        tracker.observe_readings([reading(0, 80.0), reading(1, 200.0)]);
        tracker.observe_readings([reading(0, 85.0), reading(1, 210.0)]);
        tracker.observe_readings([reading(0, 1.0)]);
        tracker.observe_readings([reading(0, 3.0), reading(1, 305.0)]);
        assert!((tracker.total_mm3 - 17.0).abs() < f64::EPSILON);
        assert!(tracker.tip_part_mm.is_some());
    }
}
