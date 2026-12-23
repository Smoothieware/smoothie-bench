//! `Snapshot` building and publishing cadence of the simulator loop (plan 03 step 3.11, spec 01 sections 1.6
//! and 1.9.1): every 33 ms of wall time and on state changes; active warnings deduplicated by code and subject,
//! at most 200.
use bench_config::MachineDefinition;
use bench_machine::pnp::PartsState;
use bench_machine::state::{PeripheralData, SnapshotOutcome};
use bench_machine::MachineState;
use bench_types::snapshot::SnapshotCounters;
use bench_types::snapshot::{
    ActuatorView, AxisView, FeederView, FullStateCheckView, HeaterView, InputView, MachineStateView, PartsView,
    PeripheralView, PlacedPartView, SensorView, SpindleView, ToolView,
};
use bench_types::warning::{default_severity, SessionWarning, WarningContext, WarningJournal};
use bench_types::{BenchLogger, LogEvent, Warning, WarningSeverity};
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Most active warnings a snapshot carries.
pub const MAX_WARNINGS: usize = 200;
const WARNING_HISTORY_LIMIT: usize = 5000;
const WARNING_PAGE_LIMIT: usize = 128;
/// Publishing period.
pub const PUBLISH_EVERY: Duration = Duration::from_millis(33);

/// Active warnings, deduplicated by code and subject (the newest message wins), oldest first, capped.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WarningLog {
    occurrence_scope: String,
    active: Vec<SessionWarning>,
    journal: VecDeque<SessionWarning>,
    journal_ids: BTreeSet<String>,
    next_index: u64,
    #[serde(with = "crate::state_json")]
    timeline: Vec<bench_types::timeline::TimelineMarker>,
    time_us: u64,
    /// Warnings raised, before deduplication.
    pub raised: u64,
}

impl Default for WarningLog {
    fn default() -> Self {
        static NEXT_SCOPE: AtomicU64 = AtomicU64::new(0);
        let instance = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
        let started_ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let occurrence_scope = format!("{started_ns:x}-{:x}-{instance:x}", std::process::id());
        Self {
            occurrence_scope,
            active: Vec::new(),
            journal: VecDeque::new(),
            journal_ids: BTreeSet::new(),
            next_index: 0,
            timeline: Vec::new(),
            time_us: 0,
            raised: 0,
        }
    }
}

impl WarningLog {
    /// The log without this process's id scope, for a checkpoint.
    pub(crate) fn portable(&self) -> Self {
        let mut saved = self.clone();
        saved.rescope("");
        saved
    }

    /// Takes a saved log; its warnings get this instance's scope.
    pub(crate) fn adopt(&mut self, mut saved: Self) {
        saved.rescope(&self.occurrence_scope);
        *self = saved;
    }

    fn rescope(&mut self, scope: &str) {
        let old = format!("w_{}_", self.occurrence_scope);
        let new = format!("w_{scope}_");
        let rename = |id: &mut String| {
            if let Some(rest) = id.strip_prefix(&old) {
                *id = format!("{new}{rest}");
            }
        };
        self.active.iter_mut().chain(&mut self.journal).for_each(|warning| rename(&mut warning.warning_id));
        self.timeline.iter_mut().for_each(|marker| rename(&mut marker.reference));
        self.journal_ids = std::mem::take(&mut self.journal_ids)
            .into_iter()
            .map(|mut id| {
                rename(&mut id);
                id
            })
            .collect();
        scope.clone_into(&mut self.occurrence_scope);
    }

    /// Records a warning; true when it is new (not a repeat of an active one).
    #[cfg(test)]
    fn push(&mut self, warning: Warning) -> bool {
        self.push_with_context(warning, WarningContext::default(), false)
    }

    /// Records typed producer evidence. Some producers already distinguish separate excursions.
    pub(crate) fn push_with_context(
        &mut self,
        warning: Warning,
        context: WarningContext,
        is_new: bool,
    ) -> bool {
        self.raised += 1;
        if let Some(index) =
            self.active.iter().position(|w| w.code == warning.code && w.subject == warning.subject)
        {
            if !is_new {
                self.active[index].message = warning.message;
                self.active[index].severity = warning.severity;
                return false;
            }
            self.active.remove(index);
        }
        if self.active.len() >= MAX_WARNINGS {
            self.active.remove(0);
        }
        let warning_id = format!("w_{}_{:x}_{:x}", self.occurrence_scope, self.time_us, self.raised);
        self.timeline.push(bench_types::timeline::TimelineMarker {
            kind: bench_types::timeline::MarkerKind::Warning,
            sim_time_us: self.time_us,
            until_us: None,
            reference: warning_id.clone(),
            label: Some(
                warning
                    .message
                    .lines()
                    .next()
                    .filter(|line| !line.is_empty())
                    .unwrap_or(&warning.code)
                    .to_owned(),
            ),
            wall_duration_us: None,
            is_truncated: None,
        });
        let occurrence = SessionWarning::first_seen(warning, warning_id, self.time_us, context);
        if self.journal_ids.insert(occurrence.warning_id.clone()) {
            if self.journal.len() == WARNING_HISTORY_LIMIT {
                let oldest = self.journal.pop_front().expect("full warning history has a first entry");
                self.journal_ids.remove(&oldest.warning_id);
            }
            self.journal.push_back(occurrence.clone());
            self.next_index += 1;
        }
        self.active.push(occurrence);
        true
    }

    pub(crate) fn cursor(&self) -> u64 {
        self.next_index
    }

    pub(crate) fn journal(&self, generation: u32, from_index: u64) -> WarningJournal {
        let oldest = self.next_index - self.journal.len() as u64;
        let from = from_index.clamp(oldest, self.next_index);
        let items: Vec<_> =
            self.journal.iter().skip((from - oldest) as usize).take(WARNING_PAGE_LIMIT).cloned().collect();
        WarningJournal {
            generation,
            dropped: oldest.saturating_sub(from_index),
            next_index: from + items.len() as u64,
            end_index: self.next_index,
            items,
        }
    }

    /// Forgets every active warning.
    pub fn clear(&mut self) {
        self.active.clear();
    }

    /// The active warnings.
    pub fn active(&self) -> &[SessionWarning] {
        &self.active
    }

    /// Rebuilds replay history from the same recording without renaming its deterministic occurrences.
    pub(crate) fn rewind(&mut self) {
        self.active.clear();
        self.timeline.clear();
        self.time_us = 0;
        self.raised = 0;
    }

    pub(crate) fn set_time(&mut self, time_us: u64) {
        self.time_us = time_us;
    }

    pub(crate) fn timeline(&self) -> &[bench_types::timeline::TimelineMarker] {
        &self.timeline
    }

    pub(crate) fn remove(&mut self, code: &str, subject: &str) {
        self.active.retain(|warning| !(warning.code == code && warning.subject.as_deref() == Some(subject)));
    }
}

/// When to publish.
#[derive(Debug, Clone)]
pub struct PublishClock {
    last: Option<Instant>,
    dirty: bool,
}

impl Default for PublishClock {
    fn default() -> Self {
        Self { last: None, dirty: true }
    }
}

impl PublishClock {
    /// A state change: publish at the next check.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// True when a snapshot is due at `now`; the caller publishes and calls [`PublishClock::published`].
    pub fn due(&self, now: Instant) -> bool {
        self.dirty || self.last.is_none_or(|last| now.duration_since(last) >= PUBLISH_EVERY)
    }

    /// Notes a publication at `now`.
    pub fn published(&mut self, now: Instant) {
        self.last = Some(now);
        self.dirty = false;
    }
}

/// Released parts kept in a snapshot.
const PLACED_PARTS_SHOWN: usize = 200;

fn parts_view(parts: &bench_machine::pnp::PartsState) -> PartsView {
    PartsView {
        feeders: parts
            .feeders
            .iter()
            .map(|f| FeederView { feeder_id: f.feeder_id.clone(), remaining: f.remaining })
            .collect(),
        holding: parts.held.iter().map(|(gripper, _)| gripper.clone()).collect(),
        placed: parts
            .placed
            .iter()
            .skip(parts.placed.len().saturating_sub(PLACED_PARTS_SHOWN))
            .map(|p| PlacedPartView { feeder_id: p.feeder_id.clone(), position_mm: p.position_mm.to_array() })
            .collect(),
        placed_total: parts.placed.len() as u64,
    }
}

/// The machine part of a snapshot.
pub fn machine_view(definition: &MachineDefinition, state: &MachineState) -> MachineStateView {
    let axes = definition
        .axes
        .iter()
        .enumerate()
        .map(|(index, axis)| {
            let position = state.axis_positions.get(index).copied().unwrap_or_default();
            AxisView {
                axis_id: axis.axis_id.0.to_string(),
                position,
                firmware_position: state.firmware_position(index),
                homed: state.homed.get(index).copied().unwrap_or(false),
                min: axis.min,
                max: axis.max,
            }
        })
        .collect();
    let actuators = state
        .actuators
        .iter()
        .map(|a| ActuatorView {
            board_id: a.board.as_str().to_owned(),
            actuator: a.actuator.0,
            steps: a.steps,
            position: a.position,
            forward_total: a.step_total_forward,
            backward_total: a.step_total_backward,
        })
        .collect();
    let tip = state.tool_pose.translation;
    let axis = state.tool_axis_part;
    MachineStateView {
        frame_impact_us: state.frame_impact.map(|hit| hit.time.0),
        impact_joint: state.frame_impact.and_then(|hit| hit.joint),
        impact_positive: state.frame_impact.is_some_and(|hit| hit.positive),
        impact_servo: state.frame_impact.is_some_and(|hit| hit.servo),
        parts: parts_view(&state.parts),
        sim_time_us: state.time.0,
        epoch: state.epoch.0,
        axes,
        actuators,
        joint_values: state.joint_values.clone(),
        tool: ToolView {
            tip_mm: [tip.x, tip.y, tip.z],
            tip_part_mm: state.tool_in_part.translation.into(),
            rest_tip_part_mm: state.rest_tool_in_part.translation.into(),
            axis: [axis.x, axis.y, axis.z],
            active_tool: state.active_tool.as_ref().map(|t| t.as_str().to_owned()),
            selected_tool_number: state.selected_tool_number,
            loaded_slot: state.loaded_slot,
            assemblies: state.assemblies.clone(),
        },
        pose_valid: state.pose_valid,
        endstops: state
            .endstops
            .iter()
            .map(|e| SensorView { id: e.endstop_id.clone(), triggered: e.triggered })
            .collect(),
        probes: state
            .probes
            .iter()
            .map(|p| SensorView { id: p.probe_id.clone(), triggered: p.triggered })
            .collect(),
        inputs: state
            .inputs
            .iter()
            .map(|i| InputView {
                input_id: i.input_id.as_str().to_owned(),
                board_id: i.board.as_str().to_owned(),
                pin: i.pin.map(|p| p.0),
                active: i.active,
                level: i.level,
                firmware_read: i.firmware_read,
            })
            .collect(),
        peripherals: state
            .peripherals
            .iter()
            .map(|p| {
                let mut view = peripheral_view(&p.peripheral_id, &p.data);
                if matches!(p.data, PeripheralData::ToolChanger { .. }) && definition.peripherals.iter().any(|device| {
                    matches!(device, bench_config::definition::PeripheralDefinition::ToolChanger(rack)
                        if rack.peripheral_id == p.peripheral_id && rack.fork.is_some() && rack.drawbar_pin.is_some())
                }) {
                    view.value = state.drawbar_fraction;
                    view.is_on = state.drawbar_fraction == 1.0;
                }
                if matches!(p.data, PeripheralData::Gripper { .. }) {
                    view.detail = gripper_detail(&p.peripheral_id, &state.parts);
                }
                view
            })
            .collect(),
        last_check: state.last_snapshot_check.as_ref().map(|c| FullStateCheckView {
            sim_time_us: c.time.0,
            board_id: c.board.as_str().to_owned(),
            max_axis_error: c.max_axis_error,
            positions_match: c.positions_match,
            totals_match: c.totals_match,
            outcome: match c.outcome {
                SnapshotOutcome::Matched => "matched",
                SnapshotOutcome::PositionJump => "position_jump",
                SnapshotOutcome::Adopted => "adopted",
            }
            .to_owned(),
        }),
    }
}

/// What a gripper holds, and where the latest released part ended up.
fn gripper_detail(id: &str, parts: &PartsState) -> String {
    let held = parts.held.iter().find(|(gripper, _)| gripper == id);
    let mut detail =
        format!("held={} placed={}", held.map_or("none", |(_, feeder)| feeder), parts.placed.len());
    if let Some(part) = parts.placed.last() {
        let [x, y, z] = part.position_mm.to_array();
        detail = format!("{detail} last={}@{x:.3},{y:.3},{z:.3} yaw={:.2}", part.feeder_id, part.yaw_deg);
    }
    detail
}

fn peripheral_view(id: &str, data: &PeripheralData) -> PeripheralView {
    let (kind, is_on, value, detail) = match data {
        PeripheralData::Spindle { on, clockwise, rpm_target, rpm_actual, cutting_ready } => (
            "spindle",
            *on,
            *rpm_actual,
            format!("rpm_target={rpm_target} clockwise={clockwise} cutting_ready={cutting_ready}"),
        ),
        PeripheralData::Extruder {
            filament_fed_mm,
            filament_left_mm,
            hot,
            retracted,
            flow_mm3_per_s,
            cold_extrusion,
        } => (
            "extruder",
            *flow_mm3_per_s > 0.0,
            *filament_fed_mm,
            format!(
                "left_mm={filament_left_mm} hot={hot} retracted={retracted} flow={flow_mm3_per_s} \
                 cold_extrusion={cold_extrusion}"
            ),
        ),
        PeripheralData::Heater { celsius, target_known, level, .. } => (
            "heater",
            *level > 0.0,
            f64::from(*celsius),
            format!(
                "target={} level={level}",
                target_known.map_or_else(|| "unknown".to_owned(), |t| t.to_string())
            ),
        ),
        PeripheralData::Fan { duty, rpm } => ("fan", *duty > 0.0, f64::from(*duty), format!("rpm={rpm}")),
        PeripheralData::Laser { on, power_w, firing } => {
            ("laser", *firing, *power_w, format!("enabled={on}"))
        }
        PeripheralData::Relay { on } => ("relay", *on, f64::from(u8::from(*on)), String::new()),
        PeripheralData::ToolChanger { drawbar_open, loaded_tool, dropped } => {
            let mut detail = format!("loaded={}", loaded_tool.as_ref().map_or("none", |t| t.as_str()));
            for (tool, [x, y, z]) in dropped {
                detail = format!("{detail} dropped={}@{x:.1},{y:.1},{z:.1}", tool.as_str());
            }
            ("tool_changer", *drawbar_open, 0.0, detail)
        }
        PeripheralData::Gripper { vacuum_on } => {
            ("gripper", *vacuum_on, f64::from(u8::from(*vacuum_on)), String::new())
        }
        PeripheralData::Servo { angle_deg, duty } => {
            ("servo", *duty > 0.0, *angle_deg, format!("duty={duty}"))
        }
        PeripheralData::Feeder { advances } => ("feeder", false, f64::from(*advances), String::new()),
        PeripheralData::Sensor { level } => ("sensor", *level, f64::from(u8::from(*level)), String::new()),
    };
    let spindle = match data {
        PeripheralData::Spindle { clockwise, rpm_target, cutting_ready, .. } => Some(SpindleView {
            target_rpm: *rpm_target,
            clockwise: *clockwise,
            cutting_ready: *cutting_ready,
        }),
        _ => None,
    };
    let heater = match data {
        PeripheralData::Heater { celsius, reported, target_known, .. } => Some(HeaterView {
            actual_c: reported.then_some(*celsius),
            target_c: *target_known,
        }),
        _ => None,
    };
    PeripheralView { peripheral_id: id.to_owned(), kind: kind.to_owned(), is_on, value, detail, spindle, heater }
}

/// Wall clock in milliseconds since the Unix epoch.
pub fn wall_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Records a warning (counted; logged when it is new).
pub(crate) fn push_warning(
    warnings: &mut WarningLog,
    counters: &mut SnapshotCounters,
    logger: &dyn BenchLogger,
    w: Warning,
) {
    push_contextual_warning(warnings, counters, logger, w, WarningContext::default(), false);
}

pub(crate) fn push_contextual_warning(
    warnings: &mut WarningLog,
    counters: &mut SnapshotCounters,
    logger: &dyn BenchLogger,
    w: Warning,
    context: WarningContext,
    is_new: bool,
) {
    counters.warnings += 1;
    let event = LogEvent::ProcessWarning {
        code: w.code.clone(),
        subject: w.subject.clone(),
        message: w.message.clone(),
    };
    if warnings.push_with_context(w, context, is_new) {
        logger.log(event);
    }
}

/// Severity of a catalogued warning code (`Caution` for an unknown one).
pub(crate) fn severity_of(code: &str) -> WarningSeverity {
    default_severity(code).unwrap_or(WarningSeverity::Caution)
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // the tests compare values copied through unchanged
mod tests {
    use super::*;
    use bench_types::WarningSeverity;

    fn warning(code: &str, subject: &str, message: &str) -> Warning {
        Warning {
            code: code.into(),
            severity: WarningSeverity::Caution,
            subject: Some(subject.into()),
            message: message.into(),
        }
    }

    #[test]
    fn heater_distinguishes_unreported_and_zero() {
        for reported in [false, true] {
            let data = PeripheralData::Heater {
                celsius: 0.0,
                target_known: Some(60.0),
                level: 0.0,
                reported,
            };
            let view = peripheral_view("bed", &data);
            assert_eq!(view.heater, Some(HeaterView { actual_c: reported.then_some(0.0), target_c: Some(60.0) }));
            assert_eq!(view.spindle, None);
        }
    }

    #[test]
    fn coasting_spindle_reports_actual_and_commanded_speed_separately() {
        let data = PeripheralData::Spindle {
            on: false,
            clockwise: false,
            rpm_target: 0.0,
            rpm_actual: 420.0,
            cutting_ready: false,
        };
        let view = peripheral_view("spindle", &data);
        assert_eq!(view.value, 420.0);
        assert_eq!(view.spindle, Some(SpindleView { target_rpm: 0.0, clockwise: false, cutting_ready: false }));
        let fan = peripheral_view("fan", &PeripheralData::Fan { duty: 0.5, rpm: 0.0 });
        assert_eq!(fan.spindle, None);
    }

    #[test]
    fn warning_journal_replays_transient_occurrences_and_exposes_its_retention_boundary() {
        let mut log = WarningLog::default();
        let context = WarningContext {
            axis_id: Some("x".into()),
            position_mm: Some([10.0, 20.0, 30.0]),
            ..WarningContext::default()
        };
        assert!(log.push_with_context(
            warning("machine.out_of_travel", "x", "outside"),
            context.clone(),
            true
        ));
        log.clear();
        let page = log.journal(7, 0);
        assert_eq!(page.items[0].context, context);
        assert_eq!((page.generation, page.dropped, page.next_index, page.end_index), (7, 0, 1, 1));
        assert_eq!(log.journal(7, page.next_index).items, []);

        for index in 0..WARNING_HISTORY_LIMIT {
            assert!(log.push(warning("c.d", &index.to_string(), "later")));
        }
        let page = log.journal(7, 0);
        assert_eq!(page.dropped, 1);
        assert_eq!(page.items.len(), WARNING_PAGE_LIMIT);
        assert_eq!(page.items[0].subject.as_deref(), Some("0"));
        let next = log.journal(7, page.next_index);
        assert_eq!(next.dropped, 0);
        assert_eq!(next.items[0].subject.as_deref(), Some("128"));
        assert_eq!(next.end_index, WARNING_HISTORY_LIMIT as u64 + 1);
    }

    #[test]
    fn warnings_deduplicate_and_cap() {
        let mut log = WarningLog::default();
        log.set_time(25);
        assert!(log.push(warning("a.b", "board0", "one")));
        let warning_id = log.active()[0].warning_id.clone();
        log.set_time(30);
        assert!(!log.push(warning("a.b", "board0", "two")));
        assert!(log.push(warning("a.b", "board1", "three")));
        assert_eq!(log.active().len(), 2);
        assert_eq!(log.active()[0].message, "two");
        assert_eq!(log.active()[0].warning_id, warning_id);
        assert_eq!(log.active()[0].sim_time_us, 25);
        assert_eq!(log.timeline()[0].reference, warning_id);
        assert_eq!(log.timeline()[0].label.as_deref(), Some("one"));
        assert_eq!(log.timeline()[1].label.as_deref(), Some("three"));
        for index in 0..300 {
            log.push(warning("c.d", &format!("s{index}"), "x"));
        }
        assert_eq!(log.active().len(), MAX_WARNINGS);
        assert_eq!(log.raised, 303);
        log.clear();
        assert!(log.active().is_empty());
        log.set_time(25);
        assert!(log.push(warning("a.b", "board0", "one")));
        assert_ne!(log.active()[0].warning_id, warning_id, "a recurrence gets a new identity");
        log.rewind();
        log.set_time(25);
        assert!(log.push(warning("a.b", "board0", "one")));
        assert_eq!(log.active()[0].warning_id, warning_id, "replay restores the same occurrence");
        let mut next = WarningLog::default();
        next.set_time(25);
        assert!(next.push(warning("a.b", "board0", "one")));
        assert_ne!(
            next.active()[0].warning_id,
            warning_id,
            "a new simulation does not reuse an old acknowledgement"
        );
    }

    #[test]
    fn publish_clock_is_periodic_and_dirty_driven() {
        let mut clock = PublishClock::default();
        let start = Instant::now();
        assert!(clock.due(start), "first snapshot at once");
        clock.published(start);
        assert!(!clock.due(start + Duration::from_millis(10)));
        assert!(clock.due(start + Duration::from_millis(33)));
        clock.mark_dirty();
        assert!(clock.due(start + Duration::from_millis(1)));
    }
}

#[cfg(test)]
mod gripper_tests;
