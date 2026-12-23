//! Load monitor and flow controller (spec 12 section 12.11, plan 12 AR-19): load signals in, a state
//! (Running, Throttled, Held) and a grant window target out. Pure: the caller passes wall time in ms, so the
//! state machine is tested with a fake clock.
//!
//! Marks: `queue_high_water` throttles above 50 % for 200 ms, holds above 75 % for 200 ms, releases below
//! 25 %; `simulation_lag` throttles above `lag_throttle_ms`, holds above `lag_hold_ms`, releases below
//! `lag_release_ms` (simulated ms, already scaled by the playback speed); `memory_budget` throttles after 1 s
//! over budget, holds after 2 s, releases under 90 % of the budget; `refinement_backlog`, `user_pause`,
//! `compatibility_blocked` and `simulator_recovering` hold at once. A Held period lasts at least 300 ms; more
//! than 10 entries into Held per minute raise `FLOW_HELD_REPEATED`.
use bench_types::resolution::{FlowCause, FlowEvent, FlowState, FlowStateKind};
use std::collections::{BTreeMap, VecDeque};

/// Evaluation period of the load monitor, ms.
pub const TICK_MS: u64 = 100;
/// Shortest Held period, ms.
pub const MIN_HELD_MS: u64 = 300;
/// Furthest a probing tool may travel within one grant window near contact, µm (20 mm/s for the default 50 µs).
const PROBE_TRAVEL_UM: u64 = 1;
/// Held entries per minute above which `FLOW_HELD_REPEATED` is raised.
pub const HELD_REPEAT_LIMIT: usize = 10;
/// Flow periods kept for `GET .../resolution`.
pub const HISTORY: usize = 20;

/// Flow-control configuration (defaults of spec 12.11).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowConfig {
    /// Target in Running, µs.
    pub window_nominal_us: u64,
    /// Smallest target while Throttled, µs.
    pub window_min_us: u64,
    /// Ring clamp: `window_ring_fraction * ring_capacity_records / worst_case_records_per_us` (`None`: no
    /// ring known).
    pub window_max_us: Option<u64>,
    /// Probe lockstep window, µs (Part B).
    pub probe_window_us: u64,
    /// Lag marks, simulated ms.
    pub lag_throttle_ms: f64,
    /// Lag hold mark.
    pub lag_hold_ms: f64,
    /// Lag release mark.
    pub lag_release_ms: f64,
    /// "Resume now" duration, ms.
    pub override_ms: u64,
    /// Whether a load Held resumes by itself.
    pub resume_automatically: bool,
}

impl Default for FlowConfig {
    fn default() -> Self {
        Self {
            window_nominal_us: 1000,
            window_min_us: 250,
            window_max_us: None,
            probe_window_us: 50,
            lag_throttle_ms: 250.0,
            lag_hold_ms: 500.0,
            lag_release_ms: 100.0,
            override_ms: 10_000,
            resume_automatically: true,
        }
    }
}

impl FlowConfig {
    /// `window_ring_fraction * ring_capacity_records / worst_case_records_per_us`, µs.
    #[must_use]
    pub fn ring_window_us(
        ring_capacity_records: u32,
        worst_case_records_per_us: f64,
        fraction: f64,
    ) -> Option<u64> {
        (worst_case_records_per_us > 0.0).then(|| {
            (fraction * f64::from(ring_capacity_records) / worst_case_records_per_us).max(1.0) as u64
        })
    }
}

/// The configuration after pace settings (spec 06 section 6.19), or why they do not fit.
///
/// # Errors
/// A window outside 250 µs to 1 s, a probe window above the window, or lag marks not in order below the hold mark.
pub fn apply_pace_patch(
    mut cfg: FlowConfig,
    patch: &bench_types::resolution::FlowSettingsPatch,
) -> Result<FlowConfig, String> {
    if let Some(window) = patch.window_us {
        if !(250..=1_000_000).contains(&window) {
            return Err(format!("window_us {window} is outside 250 to 1000000"));
        }
        cfg.window_nominal_us = window;
        cfg.window_min_us = (window / 4).max(1);
    }
    if let Some(probe) = patch.probe_window_us {
        cfg.probe_window_us = probe;
    }
    if cfg.probe_window_us == 0 || cfg.probe_window_us > cfg.window_nominal_us {
        return Err("probe_window_us must be above 0 and at most window_us".into());
    }
    if let Some(on) = patch.is_auto_resume {
        cfg.resume_automatically = on;
    }
    if let Some(engage) = patch.lag_engage_us {
        cfg.lag_throttle_ms = engage as f64 / 1000.0;
    }
    if let Some(release) = patch.lag_release_us {
        cfg.lag_release_ms = release as f64 / 1000.0;
    }
    if !(cfg.lag_release_ms > 0.0
        && cfg.lag_release_ms < cfg.lag_throttle_ms
        && cfg.lag_throttle_ms < cfg.lag_hold_ms)
    {
        return Err(format!(
            "lag marks must satisfy 0 < release < engage < {} ms (hold mark)",
            cfg.lag_hold_ms
        ));
    }
    Ok(cfg)
}

/// One evaluation of the load signals.
#[allow(clippy::struct_excessive_bools)] // One flag per spec 12 load signal; they are independent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadSample {
    /// Record channel fill, 0 to 1.
    pub queue_fill: f64,
    /// Newest received simulated time minus processed, simulated ms scaled by the playback speed.
    pub lag_ms: f64,
    /// The planner could not fit the budget after coarsening.
    pub over_budget: bool,
    /// Memory in use over the budget (0 when unlimited).
    pub budget_ratio: f64,
    /// A correctness refinement is pending beyond the lookahead.
    pub critical_refine_late: bool,
    /// Probe lockstep engaged (Part B).
    pub probe_pending: bool,
    /// Feed of the pending probing move, µm/s (0 when unknown).
    pub probe_feed_um_s: u32,
    /// The user paused playback.
    pub user_paused: bool,
    /// A blocking compatibility finding in strict mode.
    pub compatibility_blocked: bool,
    /// The simulator is recovering.
    pub simulator_recovering: bool,
    /// Firmware capture-ring drops so far (all boards).
    pub dropped_records: u64,
}

/// Result of one evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowDecision {
    /// New state.
    pub flow: FlowState,
    /// Warning codes raised by this evaluation (`FLOW_THROTTLED`, `FLOW_HELD`, `FLOW_HELD_REPEATED`,
    /// `FLOW_RING_DROPPED`).
    pub raised: Vec<&'static str>,
    /// The state changed.
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Grade {
    Throttle,
    Hold,
}

/// The flow controller of one machine.
#[derive(Clone, Debug)]
pub struct FlowControl {
    cfg: FlowConfig,
    flow: FlowState,
    window_us: u64,
    /// Growing towards a raised target without any throttle cause.
    is_ramping: bool,
    engaged: BTreeMap<FlowCause, Grade>,
    queue_over: [Option<u64>; 2],
    memory_since: Option<u64>,
    held_since: Option<u64>,
    held_entries: VecDeque<u64>,
    last_adjust_ms: u64,
    override_until_ms: Option<u64>,
    awaiting_resume: bool,
    dropped_seen: u64,
    history: VecDeque<FlowEvent>,
    open_since_ms: Option<u64>,
    held_elapsed_ms: BTreeMap<FlowCause, u64>,
    last_sample_ms: Option<u64>,
}

impl FlowControl {
    /// A controller in Running at the nominal window.
    #[must_use]
    pub fn new(cfg: FlowConfig) -> Self {
        let mut this = Self {
            cfg,
            flow: FlowState::default(),
            window_us: 0,
            is_ramping: false,
            engaged: BTreeMap::new(),
            queue_over: [None; 2],
            memory_since: None,
            held_since: None,
            held_entries: VecDeque::new(),
            last_adjust_ms: 0,
            override_until_ms: None,
            awaiting_resume: false,
            dropped_seen: 0,
            history: VecDeque::new(),
            open_since_ms: None,
            held_elapsed_ms: BTreeMap::new(),
            last_sample_ms: None,
        };
        this.window_us = this.nominal();
        this.flow.window_us = this.window_us;
        this
    }

    /// Configuration in force.
    #[must_use]
    pub fn config(&self) -> &FlowConfig {
        &self.cfg
    }

    /// Changes marks and windows (settings); the state is kept.
    pub fn set_config(&mut self, cfg: FlowConfig) {
        // An unthrottled window still grows into a larger target step by step, but that is not a slowdown.
        let was_nominal = self.window_us >= self.nominal();
        self.cfg = cfg;
        self.window_us = self.window_us.min(self.nominal());
        self.is_ramping = was_nominal && self.window_us < self.nominal();
    }

    /// Nominal window clamped to the ring limit.
    #[must_use]
    pub fn window_max_us(&self) -> u64 {
        self.nominal()
    }

    fn nominal(&self) -> u64 {
        let n = self.cfg.window_nominal_us;
        self.cfg.window_max_us.map_or(n, |m| n.min(m)).max(1)
    }

    /// Current state.
    #[must_use]
    pub fn state(&self) -> &FlowState {
        &self.flow
    }

    /// "Resume now": lifts overridable load causes for `override_ms` at the minimum window.
    pub fn force_resume(&mut self, now_ms: u64) {
        self.override_until_ms = Some(now_ms + self.cfg.override_ms);
        self.awaiting_resume = false;
        self.engaged.retain(|c, _| !c.allows_resume_now());
        self.held_since = None;
        self.window_us = self.cfg.window_min_us.min(self.nominal());
    }

    /// Until when "Resume now" is in force.
    #[must_use]
    pub fn override_until_ms(&self) -> Option<u64> {
        self.override_until_ms
    }

    /// The "Resume automatically" setting.
    pub fn set_resume_automatically(&mut self, on: bool) {
        self.cfg.resume_automatically = on;
        if on {
            self.awaiting_resume = false;
        }
    }

    /// Held entries in the 60 s before `now_ms`.
    #[must_use]
    pub fn held_entries_last_minute(&self, now_ms: u64) -> usize {
        self.held_entries.iter().filter(|t| now_ms.saturating_sub(**t) < 60_000).count()
    }

    /// The last Throttled and Held periods, oldest first.
    #[must_use]
    pub fn history(&self) -> Vec<FlowEvent> {
        self.history.iter().cloned().collect()
    }

    fn grade_load(&mut self, s: &LoadSample, now_ms: u64) {
        let lifted = self.override_until_ms.is_some_and(|t| now_ms < t);
        if !lifted {
            self.override_until_ms = None;
        }
        // Queue: marks must persist 200 ms.
        let persist = |since: &mut Option<u64>, over: bool| {
            if over {
                let t = *since.get_or_insert(now_ms);
                now_ms.saturating_sub(t) >= 200
            } else {
                *since = None;
                false
            }
        };
        let q_hold = persist(&mut self.queue_over[1], s.queue_fill > 0.75);
        let q_throttle = persist(&mut self.queue_over[0], s.queue_fill > 0.5);
        self.mark(FlowCause::QueueHighWater, q_hold, q_throttle, s.queue_fill < 0.25, lifted);
        self.mark(
            FlowCause::SimulationLag,
            s.lag_ms > self.cfg.lag_hold_ms,
            s.lag_ms > self.cfg.lag_throttle_ms,
            s.lag_ms < self.cfg.lag_release_ms,
            lifted,
        );
        let over_for = if s.over_budget {
            now_ms.saturating_sub(*self.memory_since.get_or_insert(now_ms))
        } else {
            self.memory_since = None;
            0
        };
        let released = !s.over_budget && s.budget_ratio < 0.9;
        self.mark(
            FlowCause::MemoryBudget,
            s.over_budget && over_for >= 2000,
            s.over_budget && over_for >= 1000,
            released,
            lifted,
        );
        self.mark(
            FlowCause::RefinementBacklog,
            s.critical_refine_late,
            false,
            !s.critical_refine_late,
            false,
        );
    }

    #[allow(clippy::fn_params_excessive_bools)] // The four transition conditions of one cause, evaluated by the caller.
    fn mark(&mut self, cause: FlowCause, hold: bool, throttle: bool, release: bool, lifted: bool) {
        if lifted {
            self.engaged.remove(&cause);
            return;
        }
        let now = if hold {
            Some(Grade::Hold)
        } else if throttle {
            Some(Grade::Throttle)
        } else {
            None
        };
        match (now, self.engaged.get(&cause).copied()) {
            (Some(g), Some(old)) => {
                self.engaged.insert(cause, g.max(old));
            }
            (Some(g), None) => {
                self.engaged.insert(cause, g);
            }
            (None, Some(_)) if release => {
                self.engaged.remove(&cause);
            }
            _ => {}
        }
    }

    fn set(&mut self, cause: FlowCause, on: bool) {
        if on {
            self.engaged.insert(cause, Grade::Hold);
        } else {
            self.engaged.remove(&cause);
        }
    }

    fn accrue_held(flow: &FlowState, totals: &mut BTreeMap<FlowCause, u64>, elapsed_ms: u64) {
        if flow.state == FlowStateKind::Held {
            for cause in flow.primary.into_iter().chain(flow.others.iter().copied()) {
                let total = totals.entry(cause).or_default();
                *total = total.saturating_add(elapsed_ms);
            }
        }
    }

    pub(crate) fn held_totals(&self, now_ms: u64) -> Vec<(FlowCause, u64)> {
        let mut totals = self.held_elapsed_ms.clone();
        if let Some(previous) = self.last_sample_ms {
            Self::accrue_held(&self.flow, &mut totals, now_ms.saturating_sub(previous));
        }
        totals.into_iter().collect()
    }

    /// Evaluates one sample at wall time `now_ms` (call every [`TICK_MS`]).
    pub fn on_sample(&mut self, s: &LoadSample, now_ms: u64, unix_ms: u64) -> FlowDecision {
        if let Some(previous) = self.last_sample_ms.replace(now_ms) {
            Self::accrue_held(&self.flow, &mut self.held_elapsed_ms, now_ms.saturating_sub(previous));
        }
        let mut raised = Vec::new();
        if s.dropped_records > self.dropped_seen {
            self.dropped_seen = s.dropped_records;
            self.cfg.window_nominal_us = (self.cfg.window_nominal_us / 2).max(self.cfg.window_min_us).max(1);
            self.window_us = self.window_us.min(self.nominal());
            raised.push("FLOW_RING_DROPPED");
        }
        self.grade_load(s, now_ms);
        self.set(FlowCause::UserPause, s.user_paused);
        self.set(FlowCause::CompatibilityBlocked, s.compatibility_blocked);
        self.set(FlowCause::SimulatorRecovering, s.simulator_recovering);
        if s.probe_pending {
            self.engaged.insert(FlowCause::ProbePending, Grade::Throttle);
        } else {
            self.engaged.remove(&FlowCause::ProbePending);
        }
        let tick = now_ms.saturating_sub(self.last_adjust_ms) >= TICK_MS;
        let holds: Vec<FlowCause> =
            self.engaged.iter().filter(|(_, g)| **g == Grade::Hold).map(|(c, _)| *c).collect();
        let throttles: Vec<FlowCause> = self
            .engaged
            .iter()
            .filter(|(c, g)| **g == Grade::Throttle && **c != FlowCause::ProbePending)
            .map(|(c, _)| *c)
            .collect();
        let was_held = self.flow.state == FlowStateKind::Held;
        let in_min_hold = self.held_since.is_some_and(|t| now_ms.saturating_sub(t) < MIN_HELD_MS);
        let primary_was = self.flow.primary;
        let mut kind;
        if !holds.is_empty() || (was_held && (in_min_hold || self.awaiting_resume)) {
            kind = FlowStateKind::Held;
        } else if !throttles.is_empty() {
            kind = FlowStateKind::Throttled;
            if tick {
                self.window_us /= 2;
            }
            if self.window_us < self.cfg.window_min_us {
                // Below the minimum: the throttle causes now hold until their release marks.
                kind = FlowStateKind::Held;
                for cause in &throttles {
                    self.engaged.insert(*cause, Grade::Hold);
                }
            }
        } else {
            kind = FlowStateKind::Running;
            if was_held {
                self.window_us = self.cfg.window_min_us.min(self.nominal());
            } else if tick && self.override_until_ms.is_none() && self.window_us < self.nominal() {
                self.window_us = (self.window_us + self.window_us.div_ceil(4)).min(self.nominal());
            }
            self.is_ramping &= self.window_us < self.nominal();
            if s.probe_pending || (self.window_us < self.nominal() && !self.is_ramping) {
                kind = FlowStateKind::Throttled;
            }
        }
        if !throttles.is_empty() || !holds.is_empty() {
            self.is_ramping = false;
        }
        if tick {
            self.last_adjust_ms = now_ms;
        }
        // Causes for the record: every engaged cause, primary by priority.
        let mut causes: Vec<FlowCause> = self.engaged.keys().copied().collect();
        causes.sort_by_key(|c| c.rank());
        if kind == FlowStateKind::Held && causes.is_empty() {
            causes = primary_was.into_iter().collect();
        }
        if kind == FlowStateKind::Held && !was_held {
            self.held_since = Some(now_ms);
            self.held_entries.push_back(now_ms);
            while self.held_entries.front().is_some_and(|t| now_ms.saturating_sub(*t) >= 60_000) {
                self.held_entries.pop_front();
            }
            raised.push("FLOW_HELD");
            if self.held_entries.len() > HELD_REPEAT_LIMIT {
                raised.push("FLOW_HELD_REPEATED");
            }
            let by_load = causes.first().is_some_and(|c| c.is_load());
            self.awaiting_resume = by_load && !self.cfg.resume_automatically;
        }
        if kind != FlowStateKind::Held {
            self.held_since = None;
        }
        if kind == FlowStateKind::Throttled && self.flow.state == FlowStateKind::Running {
            raised.push("FLOW_THROTTLED");
        }
        let window_us = match kind {
            FlowStateKind::Held => 0,
            _ if s.probe_pending => {
                // A slow approach may run longer windows and still move under [`PROBE_TRAVEL_UM`] in each.
                let by_travel = (PROBE_TRAVEL_UM * 1_000_000).checked_div(u64::from(s.probe_feed_um_s)).unwrap_or(0);
                self.cfg.probe_window_us.max(by_travel).min(self.window_us.max(1))
            }
            _ => self.window_us.max(1),
        };
        let flow = FlowState {
            state: kind,
            primary: if kind == FlowStateKind::Running { None } else { causes.first().copied() },
            others: if kind == FlowStateKind::Running {
                Vec::new()
            } else {
                causes.iter().skip(1).copied().collect()
            },
            window_us,
        };
        let changed = flow.state != self.flow.state || flow.primary != self.flow.primary;
        if changed {
            self.record(&flow, unix_ms);
        }
        self.flow = flow.clone();
        FlowDecision { flow, raised, changed }
    }

    fn record(&mut self, next: &FlowState, unix_ms: u64) {
        if let (Some(open), Some(last)) = (self.open_since_ms, self.history.back_mut()) {
            if last.duration_ms.is_none() {
                last.duration_ms = Some(unix_ms.saturating_sub(open));
            }
        }
        self.open_since_ms = None;
        if next.state == FlowStateKind::Running {
            return;
        }
        let Some(primary) = next.primary else { return };
        let mut causes = vec![primary];
        causes.extend(next.others.iter().copied());
        self.history.push_back(FlowEvent {
            state: next.state,
            primary,
            causes,
            started_unix_ms: unix_ms,
            duration_ms: None,
        });
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.open_since_ms = Some(unix_ms);
    }
}

/// Suggestion codes for the Held banner of a cause (spec 12.11 table).
#[must_use]
pub fn suggestions(cause: Option<FlowCause>, full_mode: bool) -> Vec<String> {
    let list: &[&str] = match cause {
        Some(FlowCause::QueueHighWater | FlowCause::SimulationLag) => {
            if full_mode {
                &[
                    "switch_to_optimized",
                    "coarser_pitch",
                    "lower_playback_speed",
                    "reduce_cameras",
                    "resume_now",
                ]
            } else {
                &["coarser_pitch", "lower_playback_speed", "reduce_cameras", "resume_now"]
            }
        }
        Some(FlowCause::MemoryBudget) => {
            &["raise_memory_budget", "switch_to_optimized", "coarsen_workpiece", "close_cameras"]
        }
        Some(FlowCause::RefinementBacklog | FlowCause::ProbePending) => {
            &["probe_pacing_lookahead", "lower_probe_feed"]
        }
        Some(FlowCause::UserPause) => &["resume"],
        Some(FlowCause::CompatibilityBlocked) => &["fix_compatibility"],
        Some(FlowCause::SimulatorRecovering) | None => &[],
    };
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// Where grants go (Part A: recorded for tests; Part B: the `Pace` record).
pub trait GrantSink {
    /// Sends a grant ceiling to `board`.
    ///
    /// # Errors
    /// The transport's reason.
    fn grant(&mut self, board: &str, ceiling_us: u64) -> Result<(), String>;
}

/// A sink that records grants (tests).
#[derive(Clone, Debug, Default)]
pub struct RecordingGrantSink {
    /// `(board, ceiling)` in send order.
    pub grants: Vec<(String, u64)>,
}

impl GrantSink for RecordingGrantSink {
    fn grant(&mut self, board: &str, ceiling_us: u64) -> Result<(), String> {
        self.grants.push((board.to_owned(), ceiling_us));
        Ok(())
    }
}

/// Grant window rule (spec 12.11): a new ceiling `processed + target` once the remaining window fell below
/// half the target; nothing while the target is 0 (Held) or the ceiling would not rise.
#[must_use]
pub fn next_ceiling(processed_us: u64, granted_until_us: u64, target_us: u64) -> Option<u64> {
    if target_us == 0 {
        return None;
    }
    let window = granted_until_us.saturating_sub(processed_us);
    let ceiling = processed_us + target_us;
    (window < target_us / 2 && ceiling > granted_until_us).then_some(ceiling)
}

#[cfg(test)]
mod tests;
