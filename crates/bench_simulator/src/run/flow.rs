//! Pacing under flow control (spec 12 section 12.11, plan 12 AR-19): every 100 ms of wall time the session
//! samples its load (record backlog, simulation lag, memory budget, late refinements, user pause, dropped
//! records), the flow controller decides Running, Throttled or Held and the grant window, and grants follow
//! that window; Held withholds every grant.
//!
//! Assumed: the flow window scales the existing 100 ms grant window (nominal 100 ms, minimum 25 ms) instead
//! of spec 12's 1000 µs and 250 µs, because the bench grants per pace report (plan 13 AB-13b) and a 1 ms
//! window would multiply the control traffic by 100 without changing what the user sees; the ratios, marks
//! and timings are the spec's.
use super::Simulation;
use crate::flow_control::{suggestions, FlowConfig, LoadSample, TICK_MS};
use crate::pace::{GrantInputs, PacePolicy, GRANT_AHEAD_US};
use crate::sink::ReturnOp;
use crate::snapshot::{push_warning, severity_of, wall_time_ms};
use bench_types::api::ProbePacing;
use bench_types::resolution::{FlowCause, FlowStateKind, FlowStatus, ResolutionMode};
use bench_types::snapshot::BoardPhase;
use bench_types::{LogEvent, PinIndex, Warning};

/// The flow configuration of a session (the spec's marks with the bench's grant window).
#[must_use]
pub fn session_flow_config() -> FlowConfig {
    FlowConfig {
        window_nominal_us: GRANT_AHEAD_US,
        window_min_us: GRANT_AHEAD_US / 4,
        ..FlowConfig::default()
    }
}

#[derive(Debug, Default)]
pub(super) struct FlowRates {
    received: u64,
    previous: Option<(u64, u64, u64)>,
    received_per_s: f64,
    processed_per_s: f64,
}

impl FlowRates {
    fn sample(&mut self, now_ms: u64, processed: u64) {
        if let Some((last_ms, last_received, last_processed)) = self.previous {
            let elapsed_ms = now_ms.saturating_sub(last_ms);
            if elapsed_ms < TICK_MS {
                return;
            }
            let factor = 1000.0 / elapsed_ms as f64;
            self.received_per_s = self.received.saturating_sub(last_received) as f64 * factor;
            self.processed_per_s = processed.saturating_sub(last_processed) as f64 * factor;
        }
        self.previous = Some((now_ms, self.received, processed));
    }
}

impl Simulation {
    /// Queues the grants the flow window allows at wall time `wall_now_us` (monotonic µs); runs the resolution
    /// manager and samples the load every 100 ms.
    pub fn pace(&mut self, wall_now_us: u64) {
        let now_ms = wall_now_us / 1000;
        self.timeline.set_wall_us(wall_now_us);
        self.complete_live_steps();
        self.check_unread_inputs(wall_now_us);
        self.tick_resolution(now_ms);
        let (armed, probe_pending, forecast) = self.probe_pacing();
        let state = self.flow.state();
        let was_probe_pending =
            state.primary == Some(FlowCause::ProbePending) || state.others.contains(&FlowCause::ProbePending);
        if was_probe_pending != probe_pending || self.flow_sampled_ms.is_none_or(|t| now_ms >= t + TICK_MS) {
            self.flow_sampled_ms = Some(now_ms);
            self.sample_flow(now_ms, wall_now_us, probe_pending);
        }
        let held = self.flow.state().state == FlowStateKind::Held;
        let window = self.flow.state().window_us.max(1);
        let blocked = self.failed.is_some() || self.compatibility_blocked();
        if self.speed_clock.is_none()
            && !self.paused()
            && !held
            && !blocked
            && self
                .boards
                .iter()
                .any(|track| track.phase == BoardPhase::Running && track.reported_at_us.is_some())
        {
            self.anchor_speed(wall_now_us);
        }
        let pending_override_us = if self.probe_pacing_mode == ProbePacing::Lockstep {
            self.pending_probe_deadline().into_iter().chain(forecast).min()
        } else {
            None
        };
        for track in &mut self.boards {
            if track.is_rejoining() {
                continue;
            }
            let awaiting_ready = track.probe_cycle.is_some_and(|cycle| !cycle.ready);
            let homing = track.homing_cycle.is_some() || !track.endstop_edges.is_empty();
            if (armed || awaiting_ready || homing)
                && track.held_limit_us.is_none_or(|limit| limit < track.granted_us)
            {
                continue;
            }
            let board_window = self
                .machine
                .as_ref()
                .map_or(window, |machine| super::endstops::grant_window(machine, track, window));
            let board_window =
                if armed { board_window.min(super::probes::ARMED_WINDOW_US) } else { board_window };
            let pending_override_us = pending_override_us
                .into_iter()
                .chain(track.endstop_edges.iter().map(|(edge, _)| edge.at.0))
                .min();
            let turns = self.machine.as_ref().and_then(|machine| machine.work_turns(bench_types::SimTime(track.granted_us)));
            // End the grant at the next index crossing. A fixed sampling period
            // quantizes the firmware's reciprocal-period RPM measurement.
            let board_window = if let (Some(machine), Some(now)) = (&self.machine, turns) {
                let at = |dt| machine.work_turns(bench_types::SimTime(track.granted_us + dt)).unwrap_or(now);
                let mut high = board_window.min(10_000);
                let next = at(high);
                if (next - now).abs() < 1e-8 {
                    board_window.min(25_000)
                } else {
                    if next.floor() != now.floor() {
                        let mut low = 0;
                        while high > low + 1 {
                            let mid = (low + high) / 2;
                            if at(mid).floor() == now.floor() { low = mid; } else { high = mid; }
                        }
                    }
                    high
                }
            } else { board_window };
            let playback_cap = track
                .step_target_us
                .or_else(|| self.speed_clock.map(|clock| clock.cap(wall_now_us, board_window)));
            let inputs = GrantInputs {
                reported_at_us: track.reported_at_us,
                granted_us: track.granted_us,
                board_ready: track.phase == BoardPhase::Running && !blocked,
                paused: held || ((self.paused || self.quiesced) && track.step_target_us.is_none()),
                pending_override_us,
                speed_cap_us: playback_cap,
                clock_step_min_us: if track.step_target_us.is_some() || turns.is_some() { 0 } else { crate::pace::MIN_CLOCK_STEP_US },
            };
            if let Some(limit) = (PacePolicy { window_us: board_window }).next_grant(&inputs) {
                track.granted_us = limit;
                track.grant_window_us = board_window;
                self.counters.grants += 1;
                self.first_grant_sent = true;
                let pending = self.pending.entry(track.slot).or_default();
                if let Some(cycle) = track.probe_cycle.as_mut().filter(|cycle| !cycle.ready) {
                    pending.push(ReturnOp::ProbeReady { pin: cycle.pin, token: cycle.token });
                    cycle.ready = true;
                }
                if let Some(cycle) = track.homing_cycle.as_mut().filter(|cycle| !cycle.ready) {
                    pending.push(ReturnOp::ProbeReady {
                        pin: PinIndex(bench_wire::HOMING_READY_INDEX),
                        token: cycle.token,
                    });
                    cycle.ready = true;
                }
                if let Some(turns) = turns {
                    // PI5, 1000 pulses/rev, four quadrature transitions per pulse.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let sample = ReturnOp::Encoder(133, (turns * 4000.0).floor().rem_euclid(65536.0) as u32,
                        turns.floor().rem_euclid(4294967296.0) as u32);
                    pending.push(sample);
                }
                pending.push(ReturnOp::Grant(limit));
            }
        }
    }

    fn tick_resolution(&mut self, now_ms: u64) {
        let probes = self.precision_probe_samples();
        let mut out = self.host.tick_resolution(now_ms, self.logger.as_ref());
        self.host.tick_precision(probes, now_ms, &mut out);
        for (code, message) in &out.warnings {
            let w = Warning {
                code: (*code).to_owned(),
                severity: severity_of(code),
                subject: None,
                message: message.clone(),
            };
            push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), w);
        }
        if out.changed {
            self.publish.mark_dirty();
        }
        self.resolution_load = out;
    }

    /// Ingest load set by the control loop: the fraction of the record queue in use and the simulated time
    /// (µs) of the newest queued event (0 when unknown).
    pub fn set_ingest_load(&mut self, fill: f64, received_us: u64) {
        self.queue_fill = if fill.is_finite() { fill.clamp(0.0, 1.0) } else { 0.0 };
        self.received_us = received_us;
    }

    /// Latest cumulative count of wire records received by the live ingest pipeline.
    pub(crate) fn set_ingest_records(&mut self, received: u64) {
        self.rates.received = received;
    }

    /// Received but not yet processed simulated time, µs. Not the grant limit: the firmware reports the limit
    /// it was granted, which runs a grant window ahead of any record even while the board is idle.
    fn lag_us(&self) -> u64 {
        let processed = self.boards.iter().map(|t| t.sim_time_us).max().unwrap_or(0);
        self.received_us.saturating_sub(processed)
    }

    fn sample_flow(&mut self, now_ms: u64, wall_us: u64, probe_pending: bool) {
        self.rates.sample(now_ms, self.counters.events);
        let load = &self.resolution_load;
        let sample = LoadSample {
            queue_fill: self.queue_fill,
            lag_ms: self.lag_us() as f64 / 1000.0,
            over_budget: load.over_budget,
            budget_ratio: load.budget_ratio,
            critical_refine_late: load.refine_late,
            probe_pending,
            probe_feed_um_s: self.boards.iter().find_map(|board| board.probe_cycle.map(|cycle| cycle.feed_um_s)).unwrap_or(0),
            user_paused: self.paused() && !self.is_live_stepping(),
            compatibility_blocked: self.failed.is_some() || self.compatibility_blocked(),
            simulator_recovering: false,
            dropped_records: self.boards.iter().map(|t| t.dropped).sum(),
        };
        let before = self.flow.state().clone();
        let decision = self.flow.on_sample(&sample, now_ms, wall_time_ms());
        for code in &decision.raised {
            let w = Warning {
                code: (*code).to_owned(),
                severity: severity_of(code),
                subject: None,
                message: match *code {
                    "FLOW_RING_DROPPED" => "Firmware dropped records. The simulator halved the grant window.",
                    "FLOW_THROTTLED" => "The simulator shortened the firmware grant window.",
                    "FLOW_HELD" => "The simulator withheld further firmware time grants.",
                    "FLOW_HELD_REPEATED" => "The simulation was held more than 10 times in a minute.",
                    _ => code,
                }
                .to_owned(),
            };
            push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), w);
        }
        let after = self.flow.state();
        if !self.is_replay && (decision.changed || before.others != after.others) {
            let causes: Vec<_> = if after.state == FlowStateKind::Held {
                after.primary.iter().chain(&after.others).copied().collect()
            } else {
                Vec::new()
            };
            let time = self.boards.first().map_or(0, |board| board.sim_time_us);
            self.timeline.holds(time, wall_us, &causes);
        }
        if decision.changed {
            self.logger.log(LogEvent::FlowStateChanged {
                from: before.state.as_str().to_owned(),
                to: after.state.as_str().to_owned(),
                primary: after.primary.map_or("none", |c| c.as_str()).to_owned(),
                window_us: after.window_us,
            });
            self.flow_since_unix_ms = wall_time_ms();
            self.publish.mark_dirty();
        }
    }

    /// The flow figures for snapshots and `GET .../resolution`.
    #[must_use]
    pub fn flow_status(&self) -> FlowStatus {
        let flow = self.flow.state().clone();
        let full = self.host.workpiece().is_some_and(|w| w.config().resolution_mode == ResolutionMode::Full);
        let now_ms = self.flow_sampled_ms.unwrap_or(0);
        FlowStatus {
            suggestions: suggestions(flow.primary, full),
            flow,
            since_unix_ms: self.flow_since_unix_ms,
            records_in_per_s: self.rates.received_per_s,
            processed_per_s: self.rates.processed_per_s,
            backlog_ms: self.lag_us() as f64 / 1000.0,
            queue_fill: self.queue_fill,
            dropped_records: self.boards.iter().map(|t| t.dropped).sum(),
            held_entries_last_minute: self.flow.held_entries_last_minute(now_ms) as u32,
            resume_automatically: self.flow.config().resume_automatically,
            override_until_unix_ms: self
                .flow
                .override_until_ms()
                .map(|t| wall_time_ms().saturating_add(t.saturating_sub(now_ms))),
            first_grant_sent: self.first_grant_sent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_reports_measured_receive_and_processing_rates() {
        let mut sim = Simulation::new("rates", 1, std::sync::Arc::new(bench_types::NullLogger));
        sim.pace(0);
        sim.set_ingest_records(250);
        sim.counters.events = 150;
        sim.set_ingest_load(0.25, 3_000);
        sim.pace(250_000);
        let sampled = sim.flow_status();
        assert!((sampled.records_in_per_s - 1_000.0).abs() < f64::EPSILON);
        assert!((sampled.processed_per_s - 600.0).abs() < f64::EPSILON);
        assert!((sampled.queue_fill - 0.25).abs() < f64::EPSILON);
        sim.pace(500_000);
        assert!(sim.flow_status().records_in_per_s.abs() < f64::EPSILON);
    }
}
