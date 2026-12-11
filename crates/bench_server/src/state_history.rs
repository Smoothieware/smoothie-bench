//! Machine state sampled in simulated time by the bridge.
use bench_types::snapshot::{MachineStateView, Snapshot};
use std::collections::VecDeque;
use std::sync::Arc;

const MAX_ENTRIES: usize = 18_000;
const SPAN_US: u64 = 600_000_000;
const SAMPLE_INTERVAL_US: u64 = 33_333;

#[derive(Debug, Clone)]
pub(crate) struct StateSample {
    pub sim_time_us: u64,
    pub snapshot_id: u64,
    pub generation: u32,
    pub machine: Arc<MachineStateView>,
}

#[derive(Debug, Default)]
pub(crate) struct StateHistory {
    items: VecDeque<StateSample>,
}

impl StateHistory {
    pub(crate) fn push(&mut self, snapshot: &Snapshot) {
        let Some(machine) = &snapshot.machine else { return };
        if let Some(last) = self.items.back() {
            if snapshot.sim_time_us < last.sim_time_us || machine.epoch != last.machine.epoch {
                self.items.clear();
            } else if snapshot.sim_time_us.saturating_sub(last.sim_time_us) < SAMPLE_INTERVAL_US {
                return;
            }
        }
        self.items.push_back(StateSample {
            sim_time_us: snapshot.sim_time_us,
            snapshot_id: snapshot.snapshot_id,
            generation: snapshot.generation,
            machine: Arc::new(machine.clone()),
        });
        let earliest = snapshot.sim_time_us.saturating_sub(SPAN_US);
        while self.items.len() > MAX_ENTRIES
            || self.items.front().is_some_and(|first| first.sim_time_us < earliest)
        {
            self.items.pop_front();
        }
    }

    pub(crate) fn bounds(&self) -> Option<(u64, u64)> {
        Some((self.items.front()?.sim_time_us, self.items.back()?.sim_time_us))
    }

    pub(crate) fn select(&self, from_us: u64, to_us: u64, every_us: u64) -> Vec<StateSample> {
        let mut due = from_us;
        let mut out = Vec::new();
        for item in self.items.iter().skip_while(|sample| sample.sim_time_us < from_us) {
            if item.sim_time_us > to_us {
                break;
            }
            if item.sim_time_us >= due {
                out.push(item.clone());
                due = item.sim_time_us.saturating_add(every_us);
            }
        }
        out
    }
}
