//! Raw probe contact, simulated-time debounce, and edges waiting for a board ceiling.
use super::scene::{SamplePose, Scene, SensorGeometry, SurfaceHit};
use super::sweep::Motion;
use super::{time_at, travel_for_contact, RELEASE_CLEARANCE_MM};
use bench_config::definition::ProbeDefinition;
use bench_types::api::ToolSetterResult;
use bench_types::warning::PROBE_CRASH;
use bench_types::{SimTime, Warning, WarningSeverity};
use bench_workpiece::error::WorkpieceError;
use glam::DVec3;
use std::collections::VecDeque;

const MAX_CHANGES_PER_STEP: usize = 256;
const MAX_UNDELIVERED_EDGES: usize = 4096;

#[derive(Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ContactDetail {
    pub point: DVec3,
    /// Sensor reference position when the switch changed, part frame.
    pub sensor: DVec3,
    pub body_id: Option<String>,
    pub normal: Option<DVec3>,
    pub material: Option<String>,
    pub tool_length: Option<ToolSetterResult>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Edge {
    pub is_contact: bool,
    pub due: u64,
    pub detail: ContactDetail,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PendingEdge {
    confirmed_at: SimTime,
    edge: Edge,
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Switch {
    active: bool,
    pending: Option<PendingEdge>,
    pub ready: VecDeque<Edge>,
}

impl Switch {
    pub(super) fn new(active: bool) -> Self {
        Self { active, ..Self::default() }
    }

    /// Confirm any edge whose raw level lasted through its full debounce interval.
    pub(super) fn confirm(&mut self, through: SimTime) {
        if self.pending.as_ref().is_some_and(|pending| pending.confirmed_at <= through) {
            let pending = self.pending.take().expect("confirmed edge");
            self.active = pending.edge.is_contact;
            self.ready.push_back(pending.edge);
        }
    }

    fn change(&mut self, at: SimTime, is_contact: bool, detail: ContactDetail, timing: Timing) {
        self.confirm(at);
        let confirmed_at = SimTime(at.0.saturating_add(timing.debounce));
        self.pending = (is_contact != self.active).then_some(PendingEdge {
            confirmed_at,
            edge: Edge { is_contact, due: confirmed_at.0.saturating_add(timing.latency), detail },
        });
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        self.ready.front().map(|edge| edge.due).or_else(|| self.pending.as_ref().map(|edge| edge.edge.due))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Timing {
    pub debounce: u64,
    pub latency: u64,
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ContactTracker {
    contact: Option<PhysicalContact>,
    count: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PhysicalContact {
    detail: ContactDetail,
    origin: DVec3,
    direction: Option<DVec3>,
    trigger_travel_mm: f64,
    triggered: bool,
    crash_reported: bool,
    separated_at: Option<SimTime>,
}

pub(super) struct Stroke<'a, 'poses> {
    pub motion: Motion<'poses>,
    pub scene: &'poses Scene<'a, 'poses>,
    pub sensor: SensorGeometry,
    pub carrier: &'poses str,
    pub start: SimTime,
    pub end: SimTime,
    pub continuous: bool,
}

impl Stroke<'_, '_> {
    fn pose(&self, fraction: f64) -> SamplePose {
        self.motion.start.interpolate(self.motion.end, fraction)
    }

    fn at(&self, fraction: f64) -> SimTime {
        time_at(self.start, self.end, fraction)
    }

    fn fraction(&self, at: SimTime) -> f64 {
        let duration = self.end.0.saturating_sub(self.start.0);
        if duration == 0 {
            return 1.0;
        }
        (at.0.saturating_sub(self.start.0) as f64 / duration as f64).min(1.0)
    }

    fn next_fraction(&self, fraction: f64) -> f64 {
        // Step past the closed boundary returned by the release query. At a side
        // crossing a finite beam can touch the exact exit pose even at zero margin.
        let total = self.motion.length_bound(self.scene, self.sensor);
        let step = if total > 0.0 { (1e-8 / total).max(32.0 * f64::EPSILON) } else { 1.0 };
        (fraction + step).min(1.0)
    }
}

impl ContactTracker {
    pub(super) fn touching(&self) -> bool {
        self.contact.as_ref().is_some_and(|contact| contact.separated_at.is_none())
    }

    /// An uncertified suffix can interrupt either raw level. Keep confirmed
    /// edges and reestablish the raw level at the next observable pose.
    pub(super) fn forget_uncertain_contact(&mut self, switch: &mut Switch) {
        self.contact = None;
        switch.pending = None;
    }

    pub(super) fn retract(&mut self, switch: &mut Switch, at: SimTime, point: DVec3, timing: Timing) {
        if let Some(contact) = self.contact.take() {
            if contact.triggered && contact.separated_at.is_none() {
                switch.change(at, false, release_detail(point), timing);
            }
        } else if switch.active {
            switch.change(at, false, release_detail(point), timing);
        }
    }

    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    pub(super) fn update<'a>(
        &mut self,
        switch: &mut Switch,
        stroke: &Stroke<'a, '_>,
        probe: &ProbeDefinition,
        timing: Timing,
        describe: impl Fn(f64, SurfaceHit<'a>) -> ContactDetail,
        warnings: &mut Vec<Warning>,
    ) -> Result<(), WorkpieceError> {
        let mut cursor = if stroke.continuous { 0.0 } else { 1.0 };
        if !stroke.continuous && self.contact.is_none() && switch.active && switch.pending.is_none() {
            // A restored or recovered switch remains active inside its hysteresis region.
            let present = stroke.motion.hit_between(
                stroke.scene,
                stroke.sensor,
                stroke.carrier,
                (1.0, 1.0),
                RELEASE_CLEARANCE_MM,
            )?;
            if let Some((fraction, hit)) = present {
                self.contact = Some(PhysicalContact {
                    detail: describe(fraction, hit),
                    origin: stroke.motion.end.centre,
                    direction: None,
                    trigger_travel_mm: 0.0,
                    triggered: true,
                    crash_reported: false,
                    separated_at: None,
                });
            } else {
                switch.change(stroke.end, false, release_detail(stroke.motion.end.centre), timing);
            }
            return Ok(());
        }
        for _ in 0..MAX_CHANGES_PER_STEP {
            if switch.ready.len() >= MAX_UNDELIVERED_EDGES {
                return Err(WorkpieceError::ProbeQueryInvalid(
                    "too many probe edges waiting for delivery".into(),
                ));
            }
            if let Some(contact) = &mut self.contact {
                if let Some(separated_at) = contact.separated_at {
                    let deadline = SimTime(separated_at.0.saturating_add(timing.debounce));
                    if stroke.at(cursor) < deadline && timing.debounce != 0 {
                        let last = stroke.fraction(deadline).max(cursor);
                        if let Some((reentry, _)) = stroke.motion.hit_between(
                            stroke.scene,
                            stroke.sensor,
                            stroke.carrier,
                            (cursor, last),
                            RELEASE_CLEARANCE_MM,
                        )? {
                            let at = stroke.at(reentry);
                            if at < deadline {
                                contact.separated_at = None;
                                let sensor = stroke.pose(reentry).centre;
                                switch.change(
                                    at,
                                    true,
                                    ContactDetail { sensor, ..contact.detail.clone() },
                                    timing,
                                );
                                cursor = reentry;
                                continue;
                            }
                        }
                    }
                    if deadline > stroke.end {
                        return Ok(());
                    }
                    self.contact = None;
                    if timing.debounce != 0 {
                        cursor = cursor.max(stroke.fraction(deadline));
                    }
                } else {
                    let release = if stroke.continuous {
                        stroke.motion.release_fraction(
                            stroke.scene,
                            stroke.sensor,
                            stroke.carrier,
                            cursor,
                            RELEASE_CLEARANCE_MM,
                        )?
                    } else {
                        stroke
                            .scene
                            .hit(
                                stroke.sensor,
                                stroke.motion.end,
                                stroke.carrier,
                                RELEASE_CLEARANCE_MM,
                                &[],
                                1.0,
                            )?
                            .is_none()
                            .then_some(1.0)
                    };
                    contact.advance(
                        stroke,
                        switch,
                        (cursor, release.unwrap_or(1.0)),
                        timing,
                        probe,
                        warnings,
                    );
                    let Some(release) = release else { return Ok(()) };
                    let at = stroke.at(release);
                    if contact.triggered {
                        switch.change(at, false, release_detail(stroke.pose(release).centre), timing);
                        contact.separated_at = Some(at);
                    } else {
                        self.contact = None;
                    }
                    if release == 1.0 {
                        return Ok(());
                    }
                    cursor = stroke.next_fraction(release);
                    continue;
                }
            }

            let Some((at, hit)) =
                stroke.motion.hit_between(stroke.scene, stroke.sensor, stroke.carrier, (cursor, 1.0), 0.0)?
            else {
                return Ok(());
            };
            self.count = self.count.saturating_add(1);
            self.contact = Some(PhysicalContact {
                detail: describe(at, hit),
                origin: stroke.pose(at).centre,
                direction: (stroke.motion.end.centre - stroke.motion.start.centre).try_normalize(),
                trigger_travel_mm: travel_for_contact(probe, self.count),
                triggered: false,
                crash_reported: false,
                separated_at: None,
            });
            cursor = at;
        }
        Err(WorkpieceError::ProbeQueryInvalid("probe contact changes exceeded the step work limit".into()))
    }
}

impl PhysicalContact {
    fn advance(
        &mut self,
        stroke: &Stroke<'_, '_>,
        switch: &mut Switch,
        (from, until): (f64, f64),
        timing: Timing,
        probe: &ProbeDefinition,
        warnings: &mut Vec<Warning>,
    ) {
        self.direction = self
            .direction
            .or_else(|| (stroke.motion.end.centre - stroke.motion.start.centre).try_normalize());
        let direction = self.direction.unwrap_or(DVec3::ZERO);
        let travel = |fraction| (stroke.pose(fraction).centre - self.origin).dot(direction).max(0.0);
        let advance = travel(until);
        if !self.triggered && advance >= self.trigger_travel_mm {
            let before = travel(from);
            let delta = advance - before;
            let t =
                if delta > 0.0 { ((self.trigger_travel_mm - before) / delta).clamp(0.0, 1.0) } else { 0.0 };
            let fraction = from + (until - from) * t;
            let detail = ContactDetail { sensor: stroke.pose(fraction).centre, ..self.detail.clone() };
            switch.change(stroke.at(fraction), true, detail, timing);
            self.triggered = true;
        }
        if !self.crash_reported && advance > probe.overtravel_mm {
            self.crash_reported = true;
            warnings.push(Warning {
                code: PROBE_CRASH.into(),
                severity: WarningSeverity::Problem,
                subject: Some(probe.probe_id.clone()),
                message: format!("The tip advanced {advance:.3} mm after contact."),
            });
        }
    }
}

fn release_detail(point: DVec3) -> ContactDetail {
    ContactDetail { point, sensor: point, body_id: None, normal: None, material: None, tool_length: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::probes::geometry::Primitive;
    use crate::run::probes::scene::{Obstacle, Volume};
    use crate::run::probes::target::Target;
    use bench_config::definition::ProbeTip;
    use bench_types::Isometry3;
    use bench_workpiece::journal::ChangeSource;
    use bench_workpiece::materials::MaterialTable;
    use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
    use bench_workpiece::types::{Axis, MaterialId};
    use bench_workpiece::TriDexelWorkpiece;
    use glam::DQuat;

    fn point_probe() -> ProbeDefinition {
        let record = bench_config::machine_template("mill_3axis_300").unwrap();
        let mut probe = record.definition().unwrap().probes.remove(0);
        probe.tip = ProbeTip::Point;
        probe
    }

    fn levels(stroke: &Stroke<'_, '_>, probe: &ProbeDefinition, debounce: u64) -> Vec<(bool, u64)> {
        let mut switch = Switch::default();
        let mut tracker = ContactTracker::default();
        let timing = Timing { debounce, latency: 0 };
        tracker
            .update(&mut switch, stroke, probe, timing, |_, hit| release_detail(hit.point), &mut Vec::new())
            .unwrap();
        switch.confirm(stroke.end);
        switch.ready.into_iter().map(|edge| (edge.is_contact, edge.due)).collect()
    }

    #[test]
    fn a_rotating_fixture_pulse_requires_continuous_contact_through_debounce() {
        let probe = point_probe();
        let sensor = SensorGeometry::new(&probe).unwrap();
        assert!(matches!(sensor.volume, Volume::Ball(0.0)));
        let start = Isometry3 { rotation: DQuat::from_rotation_z(-0.6), ..Isometry3::IDENTITY };
        let end = Isometry3 { rotation: DQuat::from_rotation_z(0.6), ..Isometry3::IDENTITY };
        let obstacles = [Obstacle {
            id: "rotary",
            link: "table",
            shape: Target::primitive(Primitive::Box(DVec3::new(1.0, 0.0003, 0.1)), end),
            conductive: false,
        }];
        let scene = Scene {
            stock: None,
            stock_origin: DVec3::ZERO,
            stock_id: None,
            stock_mesh: None,
            obstacles: &obstacles,
            materials: &MaterialTable::builtin(),
        };
        let pose = SamplePose { centre: DVec3::X * 0.8, direction: DVec3::Z, setter: None };
        let stroke = Stroke {
            motion: Motion { start: pose, end: pose, obstacles: &[start] },
            scene: &scene,
            sensor,
            carrier: "carrier",
            start: SimTime(0),
            end: SimTime(1000),
            continuous: true,
        };
        let short = levels(&stroke, &probe, 10);
        assert_eq!(short.len(), 2, "{short:?}");
        assert_eq!((short[0].0, short[1].0), (true, false));
        assert!(short[0].1.abs_diff(510) <= 2, "{short:?}");
        assert!(short[1].1.abs_diff(563) <= 2, "{short:?}");
        assert!(levels(&stroke, &probe, 70).is_empty());
    }

    #[test]
    fn a_cut_cylinder_retriggers_after_the_internal_gap_in_one_step() {
        let material = MaterialId(1);
        let config = WorkpieceConfig::new(
            "debounce",
            DVec3::splat(-2.0),
            DVec3::splat(4.0),
            0.2,
            InitialShape::Cylinder { axis: Axis::Z, center: DVec3::ZERO, radius: 1.0, length: 1.0, material },
        );
        let mut stock = TriDexelWorkpiece::create(config, 1).unwrap();
        stock
            .apply(
                &EditOp::SubtractBox { min: DVec3::new(-0.2, -1.2, -1.2), max: DVec3::new(0.2, 1.2, 1.2) },
                SimTime(0),
                &ChangeSource::User,
            )
            .unwrap();
        let scene = Scene {
            stock: Some(&stock),
            stock_origin: DVec3::ZERO,
            stock_id: Some("stock"),
            stock_mesh: None,
            obstacles: &[],
            materials: &MaterialTable::builtin(),
        };
        let probe = point_probe();
        let start = SamplePose { centre: DVec3::X * -1.5, direction: DVec3::Z, setter: None };
        let end = SamplePose { centre: DVec3::X * 1.5, ..start };
        let stroke = Stroke {
            motion: Motion { start, end, obstacles: &[] },
            scene: &scene,
            sensor: SensorGeometry::new(&probe).unwrap(),
            carrier: "carrier",
            start: SimTime(0),
            end: SimTime(3000),
            continuous: true,
        };
        let edges = levels(&stroke, &probe, 100);
        assert_eq!(edges.len(), 4, "{edges:?}");
        for ((level, at), (expected_level, expected_at)) in
            edges.into_iter().zip([(true, 600), (false, 1450), (true, 1800), (false, 2650)])
        {
            assert_eq!(level, expected_level);
            assert!(at.abs_diff(expected_at) <= 2, "{at} != {expected_at}");
        }
        let simultaneous =
            Stroke { motion: Motion { start, end, obstacles: &[] }, end: stroke.start, ..stroke };
        assert_eq!(levels(&simultaneous, &probe, 0), vec![(true, 0), (false, 0), (true, 0), (false, 0)]);
    }
    #[test]
    fn uncertified_contact_discards_only_the_unconfirmed_edge() {
        let mut switch = Switch::default();
        let mut tracker = ContactTracker::default();
        let timing = Timing { debounce: 10, latency: 2 };
        switch.change(SimTime(100), true, release_detail(DVec3::ZERO), timing);
        switch.change(SimTime(120), false, release_detail(DVec3::Z), timing);
        tracker.forget_uncertain_contact(&mut switch);
        switch.confirm(SimTime(130));
        assert_eq!(switch.ready.len(), 1);
        assert!(switch.active);
        assert_eq!(switch.ready[0].due, 112);
    }
}
