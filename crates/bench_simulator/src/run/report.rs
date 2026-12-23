//! The reporting side of a [`Simulation`]: session state, snapshots and per-board times.
use super::Simulation;
use crate::boards::BoardTrack;
use crate::snapshot::{machine_view, wall_time_ms};
use crate::workpiece_host::WorkpieceHost;
use bench_ingest::pipeline::BoardStreamTotals;
use bench_machine::Machine;
use bench_machine::MachineState;
use bench_types::snapshot::{BoardPhase, SessionState, SessionSummary, Snapshot};
use bench_types::LogEvent;
use bench_wire::ipc::{BoardTimeEntry, SimulatorMetrics};
use std::collections::BTreeMap;
use std::time::Instant;

impl Simulation {
    /// Why the machine definition was refused, when it was.
    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// True while grants are withheld by the user (the control loop then leaves records queued).
    pub fn paused(&self) -> bool {
        self.paused || self.quiesced
    }

    /// The machine state, when a machine is loaded.
    pub fn machine_state(&self) -> Option<&MachineState> {
        self.machine.as_ref().map(Machine::state)
    }

    /// The retained probe, endstop and tool-setter transitions at or after `since_index`.
    pub fn probe_results_after(&self, since_index: u64) -> bench_types::api::ProbeResults {
        self.probe_results.after(since_index, self.probe_pacing_mode)
    }

    /// The machine's motion state, saved in a recording that starts now.
    pub fn motion_baseline(&self) -> Option<bench_machine::Baseline> {
        self.machine.as_ref().map(Machine::baseline)
    }

    /// Starts from the motion state a recording was begun in, once the board has declared itself.
    pub fn set_motion_baseline(&mut self, baseline: bench_machine::Baseline) {
        self.initial_motion = Some(baseline);
    }

    /// The board tracks.
    pub fn boards(&self) -> &[BoardTrack] {
        &self.boards
    }

    /// Current session state; logs and marks a snapshot due when it changed.
    pub fn session_state(&mut self) -> SessionState {
        let next = if self.failed.is_some() {
            SessionState::Failed
        } else if self.boards.is_empty() {
            SessionState::WaitingForBoard
        } else if self.boards.iter().any(|t| t.restarted) {
            SessionState::BoardRestarting
        } else if self.boards.iter().any(|t| t.phase != BoardPhase::Running || t.is_rejoining()) {
            SessionState::WaitingForBoard
        } else if self.paused || self.compatibility_blocked() {
            SessionState::Held
        } else {
            SessionState::Running
        };
        if next != self.state {
            self.logger.log(LogEvent::SessionStateChanged {
                from: self.state.as_str().into(),
                to: next.as_str().into(),
                reason: self.failed.clone().unwrap_or_default(),
            });
            self.state = next;
            self.publish.mark_dirty();
        }
        next
    }

    fn input_revision(&self) -> u64 {
        self.machine.as_ref().map_or(0, bench_machine::Machine::input_revision)
    }

    /// True when a snapshot is due.
    pub fn snapshot_due(&mut self, now: Instant) -> bool {
        self.session_state();
        if self.input_revision() != self.published_input_revision {
            self.publish.mark_dirty();
        }
        self.publish.due(now)
    }

    /// Builds the next snapshot and notes it as published at `now`.
    pub fn snapshot(&mut self, now: Instant) -> Snapshot {
        let state = self.session_state();
        self.publish.published(now);
        self.published_input_revision = self.input_revision();
        self.snapshot_id += 1;
        let mut hold_causes = Vec::new();
        if self.paused {
            hold_causes.push("user_pause".to_owned());
        }
        if self.compatibility_blocked() {
            hold_causes.push("compatibility_blocked".to_owned());
        }
        if self.boards.iter().any(BoardTrack::is_rejoining) {
            hold_causes.push("simulator_recovering".to_owned());
        }
        if self.boards.iter().any(|t| t.phase != BoardPhase::Running) {
            hold_causes.push("waiting_for_declarations".to_owned());
        }
        if self.failed.is_some() {
            hold_causes.push("definition_invalid".to_owned());
        }
        let flow = self.flow.state();
        if flow.state == bench_types::resolution::FlowStateKind::Held {
            for cause in flow.primary.iter().chain(&flow.others) {
                let name = cause.as_str().to_owned();
                if !hold_causes.contains(&name) {
                    hold_causes.push(name);
                }
            }
        }
        let mut counters = self.counters.clone();
        counters.dropped = self.boards.iter().map(|t| t.dropped).sum();
        counters.warnings = self.warnings.raised;
        Snapshot {
            recording: self.recording.clone(),
            snapshot_id: self.snapshot_id,
            generation: self.generation,
            machine_id: self.machine_id.clone(),
            sim_time_us: self.boards.first().map_or(0, |t| t.sim_time_us),
            wall_time_ms: wall_time_ms(),
            session: SessionSummary {
                machine_revision: self.setup.as_ref().and_then(|setup| setup.machine_revision),
                state,
                is_paused: self.paused,
                playback_speed: self.speed,
                is_unpaced: self.is_unpaced,
                hold_causes,
                is_answer_required: self.restart_answer_required,
                boards: self.boards.iter().map(BoardTrack::view).collect(),
                can_step: self.can_step_live(),
                can_seek: false,
                max_sim_time_us: self.boards.first().map_or(0, |board| board.sim_time_us),
                wall_to_sim_ratio: 0.0,
            },
            machine: match (&self.machine, &self.setup) {
                (Some(machine), Some(setup)) => {
                    let mut view = machine_view(&setup.definition, machine.state());
                    add_laser_kerf(&mut view.peripherals, &setup.definition, &self.host);
                    Some(view)
                }
                _ => None,
            },
            counters,
            warnings: self.warnings.active().to_vec(),
            warning_history_cursor: self.warnings.cursor(),
            workpiece: self.host.summary(now),
            flow: self.flow_status(),
            resolution: self.host.resolution_stats(
                self.flow_status(),
                self.flow.history(),
                self.flow_sampled_ms.unwrap_or(0),
            ),
            extruders: self.host.extruder_views(),
            consumables: self.host.consumables(),
            probe_result_cursor: self.probe_results.cursor(),
            probe_evidence_revision: self.probe_results.evidence_revision(),
            input_history_epoch: self.input_history_epoch,
            input_revision: self.published_input_revision,
            driven_inputs: self
                .machine
                .as_ref()
                .map_or_else(Vec::new, |machine| machine.driven_inputs().items),
        }
    }

    /// The workpiece side (store publication, change entries).
    pub fn host_mut(&mut self) -> &mut WorkpieceHost {
        &mut self.host
    }

    /// Warnings raised since the session started.
    pub fn warnings_raised(&self) -> u64 {
        self.warnings.raised
    }

    /// Drops queued board writes (a journal replay must not repeat grants or overrides the boards saw).
    pub fn discard_pending(&mut self) {
        self.pending.clear();
    }

    pub(crate) fn metric_sample(
        &self,
        stream: &BTreeMap<u8, BoardStreamTotals>,
        now_ms: u64,
    ) -> SimulatorMetrics {
        let mut sample =
            SimulatorMetrics { held_ms: self.flow.held_totals(now_ms), ..SimulatorMetrics::default() };
        if !self.is_replay {
            let mut dropped = self.detached_drops.clone();
            for board in &self.boards {
                let total = dropped.entry(board.slot).or_default();
                *total = total.saturating_add(board.dropped);
            }
            sample.records = stream.iter().map(|(&slot, input)| (slot, input.lifetime_records)).collect();
            sample.dropped = dropped.into_iter().collect();
        }
        sample
    }

    /// Per-board progress for `BoardTime`.
    pub fn board_times(&self) -> Vec<BoardTimeEntry> {
        self.boards
            .iter()
            .map(|t| {
                // Same counts as the declared view, without cloning and sorting every pin name.
                let pins: std::collections::BTreeSet<&str> = t
                    .declarations
                    .pins
                    .iter()
                    .map(|p| p.name.as_str())
                    .chain(t.declarations.pwm.iter().map(|(_, name)| name.as_str()))
                    .collect();
                BoardTimeEntry {
                    board_id: t.board.as_str().to_owned(),
                    board_generation: t.generation.unwrap_or_default(),
                    stream_epoch: 0,
                    sim_time_us: t.sim_time_us,
                    paced_limit_us: t.granted_us,
                    records: t.records,
                    dropped: t.dropped,
                    input: None,
                    sampled_at_us: 0,
                    last_applied_full_state_us: t.last_full_state_us,
                    declared_actuators: t.declarations.actuators.len() as u32,
                    declared_pins: pins.len() as u32,
                }
            })
            .collect()
    }
}

/// Appends the expected cut width in the current stock to each laser head's detail.
fn add_laser_kerf(
    views: &mut [bench_types::snapshot::PeripheralView],
    definition: &bench_config::MachineDefinition,
    host: &WorkpieceHost,
) {
    for peripheral in &definition.peripherals {
        let bench_config::definition::PeripheralDefinition::Laser(laser) = peripheral else { continue };
        let Some(kerf) = host.laser_kerf_mm(laser.spot_diameter_mm) else { continue };
        if let Some(view) = views.iter_mut().find(|view| view.peripheral_id == laser.peripheral_id) {
            view.detail = format!("{} kerf_mm={kerf:.3}", view.detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn input_history_retains_transitions_between_snapshots() {
        let mut sim = Simulation::new("mill", 3, Arc::new(bench_types::RecordingLogger::default()));
        let definition = bench_config::machine_template("mill_3axis_300").unwrap().definition().unwrap();
        let config = serde_json::json!({ "definition": definition, "boards": [] });
        sim.configure("mill_3axis_300", 3, &config.to_string());
        assert!(sim.machine.is_some());
        // The machine input path can write both edges before the simulator publishes again.
        let machine = sim.machine.as_mut().unwrap();
        let id = machine
            .definition()
            .inputs
            .iter()
            .find(|def| matches!(def.kind, bench_config::definition::InputKind::Probe { .. }))
            .unwrap()
            .input_id
            .as_str()
            .to_owned();
        let before = machine.input_revision();
        machine.set_input(&id, true);
        machine.set_input(&id, false);
        let at = Instant::now();
        assert!(sim.snapshot_due(at));
        assert_eq!(sim.snapshot(at).input_revision, before + 2);
        let json =
            sim.query(bench_wire::ipc::SimQuery::InputUpdates { after_revision: before }, None).unwrap();
        let page: bench_wire::ipc::InputUpdates = serde_json::from_str(&json).unwrap();
        let probe = |rows: Vec<bench_types::api::DrivenInput>| {
            rows.into_iter().find(|row| row.role == "probe").unwrap()
        };
        let changes: Vec<_> = page.items.into_iter().map(probe).collect();
        assert_eq!(page.generation, 3);
        assert_eq!(page.dropped, 0);
        assert_eq!(changes.len(), 2);
        assert_ne!(changes[0].level, changes[1].level);
        assert_eq!(changes[0].since_sim_time_us, changes[1].since_sim_time_us);
    }
}
