//! Bounded probe history and correlation of firmware observations to modelled edges.
use bench_ingest::event::{BenchEvent, BenchEventKind, InputObservation};
use bench_types::api::{ProbePacing, ProbeResult, ProbeResults};
use bench_wire::ipc::ProbeUpdates;
use std::collections::VecDeque;

/// Retention keeps simulator replies bounded even when many contacts have occurred.
const PROBE_HISTORY_LIMIT: usize = 4096;

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::run) struct ProbeLog {
    next_index: u64,
    evidence_revision: u64,
    rows: VecDeque<ProbeRow>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProbeRow {
    result: ProbeResult,
    delivery: Option<ProbeDelivery>,
    evidence_revision: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::run) struct ProbeDelivery {
    pub(super) slot: u8,
    pub(super) generation: u32,
    pub(super) pin: bench_types::PinIndex,
    pub(super) level: bool,
    pub(super) command_id: Option<u64>,
}

impl ProbeDelivery {
    fn matches(&self, event: &BenchEvent, observation: &InputObservation) -> bool {
        self.slot == event.board
            && self.generation == event.generation
            && self.pin == observation.pin
            && u8::from(self.level) == observation.level
            && self.command_id == observation.first_read.then_some(observation.command_id)
    }
}

impl ProbeLog {
    pub(in crate::run) fn push(&mut self, mut row: ProbeResult, delivery: Option<ProbeDelivery>) {
        row.index = self.next_index;
        self.next_index += 1;
        if self.rows.len() == PROBE_HISTORY_LIMIT {
            self.rows.pop_front();
        }
        self.rows.push_back(ProbeRow { result: row, delivery, evidence_revision: 0 });
    }

    pub(in crate::run) fn observe(&mut self, event: &BenchEvent) -> bool {
        let BenchEventKind::InputObservation(observation) = &event.kind else { return false };
        // Order matters when several transitions share an effective time and level.
        let matched = self.rows.iter_mut().find_map(|row| {
            let delivery = row.delivery.as_mut()?;
            if row.result.sim_time_us == observation.requested_at.0 && delivery.matches(event, observation) {
                Some((row.result.timing.as_mut()?, delivery, &mut row.evidence_revision))
            } else {
                None
            }
        });
        let Some((timing, delivery, revision)) = matched else { return false };
        if observation.first_read {
            timing.first_read_at_us = Some(observation.observed_at.0);
        } else {
            timing.applied_at_us = Some(observation.observed_at.0);
            delivery.command_id = Some(observation.command_id);
        }
        self.evidence_revision += 1;
        *revision = self.evidence_revision;
        true
    }

    pub(in crate::run) fn cursor(&self) -> u64 {
        self.next_index
    }

    pub(in crate::run) fn evidence_revision(&self) -> u64 {
        self.evidence_revision
    }

    pub(in crate::run) fn updates(&self, since_index: u64, after_revision: u64) -> ProbeUpdates {
        ProbeUpdates {
            next_index: self.next_index,
            evidence_revision: self.evidence_revision,
            items: self
                .rows
                .iter()
                .filter(|row| row.result.index >= since_index || row.evidence_revision > after_revision)
                .map(|row| row.result.clone())
                .collect(),
        }
    }

    pub(in crate::run) fn after(&self, since_index: u64, pacing_mode: ProbePacing) -> ProbeResults {
        ProbeResults {
            pacing_mode,
            items: self
                .rows
                .iter()
                .map(|row| &row.result)
                .filter(|row| row.index >= since_index)
                .cloned()
                .collect(),
        }
    }

    pub(in crate::run) fn clear(&mut self) {
        self.rows.clear();
    }
}
