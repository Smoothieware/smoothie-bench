//! Segmentation (plan 03 step 3.8, spec 03 section 3.10): turns the stream of tool poses into
//! [`ToolMotionSegment`]s for the processes.
//!
//! The segmenter is standalone: the machine feeds it pose samples (time, tool pose in the part and machine
//! frames, actuator coordinates, extruder feed) and tool-state changes, and lends it a [`PoseOracle`] that
//! evaluates the true pose for interpolated actuator coordinates. Rules:
//!
//! 1. A segment is closed when adding the next sample would exceed a bound (length, tool rotation, duration),
//!    when the tool state changes (closed at the change time, with the old state), when the extruder feed
//!    direction changes, or on an explicit flush. A single sample interval longer than a bound is cut into
//!    equal pieces evaluated through the oracle.
//! 2. For nonlinear kinematics the pose at the quarter points of a segment is evaluated through the oracle and
//!    compared with the straight chord at the same parameter; above `max_deviation_mm` the segment is halved
//!    recursively (depth at most `max_split_depth`).
//! 3. Segments come out in time order and adjacent segments share endpoints bit for bit: the end sample of one
//!    is copied as the start of the next, never recomputed.
//! 4. A pause longer than `idle_gap_us` yields a `Dwell` segment (`from == to`) so that time-dependent processes
//!    see time pass; shorter pauses are absorbed into the motion segment.
//! 5. Out-of-order times are clamped to the latest time seen, so no segment has a negative duration.
//! 6. At most one pending segment is held.
use crate::peripherals::spindle::SpindleCurve;
use crate::sleeve::Sleeve;
use bench_types::{Isometry3, SimTime, ToolId};
use smallvec::SmallVec;

/// Segmentation bounds (`[segmentation]` of the server configuration, spec 03 3.10).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SegmentationOptions {
    /// Largest allowed distance between a curved path and its chord, mm (default 0.01).
    pub max_deviation_mm: f64,
    /// Longest segment duration, µs (default 5000).
    pub max_segment_us: u64,
    /// Longest chord, mm (default 0.5).
    pub max_length_mm: f64,
    /// Largest distance between a position passed within a segment and the segment's chord, mm (default 0.03:
    /// above the staircase of single motor steps, so only corners and curves split).
    pub max_corner_mm: f64,
    /// Largest tool rotation within one segment, degrees (default 1).
    pub max_angle_deg: f64,
    /// A pause longer than this yields a `Dwell` segment, µs (default 20 000).
    pub idle_gap_us: u64,
    /// Deepest recursive halving for nonlinear kinematics (default 6, at most 64 pieces).
    pub max_split_depth: u32,
}

impl SegmentationOptions {
    /// Bounds for boards that report whole planned moves (fast boards, plan 31): a straight move is stamped in
    /// segments of up to 5 mm or 100 ms; corners and curves still split at `max_corner_mm`.
    #[must_use]
    pub fn whole_moves() -> Self {
        Self { max_segment_us: 100_000, max_length_mm: 5.0, ..Self::default() }
    }
}

impl Default for SegmentationOptions {
    fn default() -> Self {
        Self {
            max_deviation_mm: 0.01,
            max_segment_us: 5_000,
            max_length_mm: 0.5,
            max_corner_mm: 0.03,
            max_angle_deg: 1.0,
            idle_gap_us: 20_000,
            max_split_depth: 6,
        }
    }
}

/// What a segment does. The record stream carries no G0/G1 distinction, so `Feed` means "moving while a tool
/// process is active" (spindle commanded, laser power, or filament feeding) and `Rapid` any other motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SegmentKind {
    /// Motion with no tool process active.
    Rapid,
    /// Motion with a tool process active.
    Feed,
    /// No motion; time passes.
    Dwell,
}

/// Tool state that applies to a whole segment; a change closes the open segment.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct SegmentToolState {
    /// Active tool.
    pub tool: Option<ToolId>,
    /// Physical cutter identity, stored in the machine checkpoint extension.
    #[serde(skip)]
    pub assembly_id: Option<String>,
    /// Spindle speed curve (a command changes it and closes the segment; each segment reports the speed at
    /// its start).
    pub spindle: SpindleCurve,
    /// Laser power when firing, W.
    pub laser_power: f32,
    /// A pen actuator's state; `None` on machines whose Z height lowers the pen.
    pub pen_down: Option<bool>,
}

/// One straight piece of tool motion between two times.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolMotionSegment {
    /// Sequence number, from 0 per segmenter.
    pub id: u64,
    /// Start time.
    pub t0: SimTime,
    /// End time (`t1 >= t0`).
    pub t1: SimTime,
    /// Tool pose in the part frame at `t0`.
    pub from: Isometry3,
    /// Tool pose in the part frame at `t1`.
    pub to: Isometry3,
    /// Tool pose in the machine frame at `t0`.
    pub from_machine: Isometry3,
    /// Tool pose in the machine frame at `t1`.
    pub to_machine: Isometry3,
    /// Rapid, feed or dwell.
    pub kind: SegmentKind,
    /// Active tool.
    pub tool: Option<ToolId>,
    /// Physical cutter identity, stored in the machine checkpoint extension.
    #[serde(skip)]
    pub assembly_id: Option<String>,
    /// Integrated spindle turns at both ends, including acceleration.
    pub spindle_turns: [f64; 2],
    /// Spindle speed at `t0`, rpm.
    pub spindle_rpm: f32,
    /// Speed the spindle was last commanded to (the target its speed converges to; 0 when off), rpm.
    pub spindle_target_rpm: f32,
    /// When the spindle was last commanded (on, off, speed or direction), so that a process timing its own
    /// spin-up starts it at the command, not at the next motion.
    pub spindle_command_time: SimTime,
    /// The spindle is commanded counterclockwise.
    pub spindle_counterclockwise: bool,
    /// Filament feed rate per extruder (definition order), mm/s; negative while retracting.
    pub extruder_rate_mm_s: SmallVec<[f32; 2]>,
    /// Laser power, W.
    pub laser_power: f32,
    /// A pen actuator's state; `None` on machines whose Z height lowers the pen.
    pub pen_down: Option<bool>,
    /// Filament fed per extruder over the segment (definition order), mm; negative while retracting.
    pub extruder_delta_mm: SmallVec<[f64; 2]>,
    /// Hot-end temperature per extruder (definition order) when the segment was emitted, °C; `None` before the
    /// firmware reported it.
    pub hotend_c: SmallVec<[Option<f32>; 2]>,
    /// Bed temperature when the segment was emitted, °C; `None` without a bed heater or before a report.
    pub bed_c: Option<f32>,
    /// Largest measured distance between the true path and the chord, mm (0 for linear kinematics).
    pub max_deviation_mm: f64,
}

/// One pose observation.
#[derive(Debug, Clone, Copy)]
pub struct MotionSample<'a> {
    /// When the pose was reached.
    pub time: SimTime,
    /// Tool tip in the part frame.
    pub part: Isometry3,
    /// Tool tip in the machine frame.
    pub machine: Isometry3,
    /// Actuator coordinates (the oracle's input order).
    pub actuators: &'a [f64],
    /// Filament fed per extruder, mm.
    pub extruders: &'a [f64],
}

/// Evaluates the true tool pose for interpolated actuator coordinates.
pub trait PoseOracle {
    /// Whether straight actuator motion is straight tool motion (no deviation check needed).
    fn is_linear(&self) -> bool;
    /// Tool pose in the part and machine frames, or `None` when the kinematics reject the coordinates.
    fn pose_at(&mut self, actuators: &[f64]) -> Option<(Isometry3, Isometry3)>;
}

/// A stored sample.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Sample {
    time: SimTime,
    part: Isometry3,
    machine: Isometry3,
    actuators: SmallVec<[f64; 6]>,
    extruders: SmallVec<[f64; 2]>,
}

impl Sample {
    fn from_motion(sample: &MotionSample<'_>, time: SimTime) -> Self {
        Self {
            time,
            part: sample.part,
            machine: sample.machine,
            actuators: SmallVec::from_slice(sample.actuators),
            extruders: SmallVec::from_slice(sample.extruders),
        }
    }

    fn same_place(&self, other: &Self) -> bool {
        self.part == other.part && self.machine == other.machine
    }

    /// The sample at parameter `u` between `self` and `to`: time and coordinates interpolated, pose from the
    /// oracle (straight interpolation when it rejects the coordinates).
    fn between(&self, to: &Self, u: f64, oracle: &mut dyn PoseOracle) -> Self {
        let actuators: SmallVec<[f64; 6]> =
            self.actuators.iter().zip(&to.actuators).map(|(a, b)| a + (b - a) * u).collect();
        let extruders = self.extruders.iter().zip(&to.extruders).map(|(a, b)| a + (b - a) * u).collect();
        let (part, machine) = oracle
            .pose_at(&actuators)
            .unwrap_or_else(|| (self.part.lerp_slerp(&to.part, u), self.machine.lerp_slerp(&to.machine, u)));
        Self { time: lerp_time(self.time, to.time, u), part, machine, actuators, extruders }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn lerp_time(a: SimTime, b: SimTime, u: f64) -> SimTime {
    let span = b.0.saturating_sub(a.0);
    SimTime(a.0 + ((span as f64) * u).round().min(span as f64) as u64)
}

/// Rotation angle between two orientations, degrees.
fn rotation_deg(a: &Isometry3, b: &Isometry3) -> f64 {
    a.rotation.angle_between(b.rotation).to_degrees()
}

/// Feed direction per extruder over an interval: -1, 0 or 1.
fn feed_direction(from: &Sample, to: &Sample) -> SmallVec<[i8; 2]> {
    from.extruders
        .iter()
        .zip(&to.extruders)
        .map(|(a, b)| {
            if b > a {
                1
            } else if b < a {
                -1
            } else {
                0
            }
        })
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn spindle_rpm(curve: &SpindleCurve, time: SimTime) -> f32 {
    curve.rpm_at(time) as f32
}

#[allow(clippy::cast_possible_truncation)]
fn spindle_target_rpm(curve: &SpindleCurve) -> f32 {
    curve.target_rpm as f32
}

/// The segmenter. See the module documentation for the rules.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Segmenter {
    options: SegmentationOptions,
    /// Start of the open segment (`None` before the first sample).
    start: Option<Sample>,
    /// Latest sample (the open segment's end; equal to `start` when the open segment is empty).
    end: Option<Sample>,
    /// Chord directions still allowed for the open segment.
    sleeve: Sleeve,
    /// Feed direction of the open segment (set by its first interval).
    feed: Option<SmallVec<[i8; 2]>>,
    state: SegmentToolState,
    thermal: Thermal,
    next_id: u64,
}

/// Temperatures stamped on emitted segments; they change often, so unlike the tool state a change does not
/// close the open segment.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Thermal {
    hotend_c: SmallVec<[Option<f32>; 2]>,
    bed_c: Option<f32>,
}

impl Segmenter {
    /// A segmenter with `options`.
    #[must_use]
    pub fn new(options: SegmentationOptions) -> Self {
        Self {
            options,
            start: None,
            end: None,
            feed: None,
            sleeve: Sleeve::default(),
            state: SegmentToolState::default(),
            thermal: Thermal::default(),
            next_id: 0,
        }
    }

    /// The bounds in use.
    #[must_use]
    pub fn options(&self) -> &SegmentationOptions {
        &self.options
    }

    /// Replaces the bounds; the open segment keeps going under the new ones.
    pub fn set_options(&mut self, options: SegmentationOptions) {
        self.options = options;
    }

    /// The tool state applied to the open segment.
    #[must_use]
    pub fn tool_state(&self) -> &SegmentToolState {
        &self.state
    }

    pub(crate) fn restore_assembly(&mut self, assembly: Option<String>) {
        self.state.assembly_id = assembly;
    }

    /// Latest time seen.
    #[must_use]
    pub fn time(&self) -> Option<SimTime> {
        self.end.as_ref().map(|e| e.time)
    }

    /// Forgets the open segment and the last pose without emitting (the machine jumped, for example after a
    /// reset). The next sample starts a new path.
    pub fn restart(&mut self) {
        self.start = None;
        self.end = None;
        self.feed = None;
        self.sleeve = Sleeve::default();
    }

    /// Adds a pose sample.
    pub fn push(
        &mut self,
        sample: &MotionSample<'_>,
        oracle: &mut dyn PoseOracle,
        out: &mut Vec<ToolMotionSegment>,
    ) {
        self.push_with_feed(sample, &[], oracle, out);
    }

    /// Keep a planned extrusion continuous between whole motor pulses. Only the measured
    /// filament delta contributes volume. Travel and retractions still close the segment.
    pub(crate) fn push_with_feed(
        &mut self,
        sample: &MotionSample<'_>,
        feeding: &[usize],
        oracle: &mut dyn PoseOracle,
        out: &mut Vec<ToolMotionSegment>,
    ) {
        let time = self.end.as_ref().map_or(sample.time, |e| sample.time.max(e.time));
        let next = Sample::from_motion(sample, time);
        let Some(end) = self.end.as_ref() else {
            self.start = Some(next.clone());
            self.end = Some(next);
            return;
        };
        if next.same_place(end) && next.extruders == end.extruders {
            self.advance(time, oracle, out);
            return;
        }
        if time.0 - end.time.0 > self.options.idle_gap_us {
            self.dwell_until(time, oracle, out);
        }
        let end = self.end.clone().unwrap_or_else(|| next.clone());
        let mut direction = feed_direction(&end, &next);
        for &index in feeding {
            if let Some(dir) = direction.get_mut(index) {
                if *dir == 0 {
                    *dir = 1;
                }
            }
        }
        if self.feed.as_ref().is_some_and(|f| *f != direction) {
            self.close(oracle, out);
        }
        let start = self.start.clone().unwrap_or_else(|| end.clone());
        let tolerance = self.options.max_corner_mm;
        self.sleeve.pass(end.part.translation - start.part.translation, tolerance);
        if self.fits(&start, &next)
            && self.sleeve.admits(next.part.translation - start.part.translation, tolerance)
        {
            self.extend(next, direction);
            return;
        }
        self.close(oracle, out);
        if self.fits(&end, &next) || next.time == end.time {
            self.extend(next, direction);
            return;
        }
        self.cut(&end, &next, oracle, out);
    }

    /// Time passes with no motion (any event). Emits a `Dwell` when the pause exceeds the idle gap.
    pub fn advance(&mut self, time: SimTime, oracle: &mut dyn PoseOracle, out: &mut Vec<ToolMotionSegment>) {
        let Some(end) = self.end.as_ref() else { return };
        if time > end.time && time.0 - end.time.0 > self.options.idle_gap_us {
            self.dwell_until(time, oracle, out);
        }
    }

    /// Sets the temperatures stamped on the next segments (hot end per extruder, bed); the open segment stays
    /// open.
    pub fn set_thermal(&mut self, hotend_c: SmallVec<[Option<f32>; 2]>, bed_c: Option<f32>) {
        self.thermal = Thermal { hotend_c, bed_c };
    }

    /// Applies a new tool state at `time`: the open segment is extended without motion to `time` (the tool did
    /// not move since the last sample) and closed with the old state; an empty open segment becomes a `Dwell`
    /// up to `time`, so the path stays gapless.
    pub fn set_tool_state(
        &mut self,
        time: SimTime,
        state: SegmentToolState,
        oracle: &mut dyn PoseOracle,
        out: &mut Vec<ToolMotionSegment>,
    ) {
        if state == self.state {
            return;
        }
        self.advance(time, oracle, out);
        if let Some(end) = self.end.as_mut() {
            end.time = time.max(end.time);
        }
        self.close(oracle, out);
        self.state = state;
    }

    /// Closes the open segment (end of stream, dwell command, before a jump).
    pub fn flush(&mut self, oracle: &mut dyn PoseOracle, out: &mut Vec<ToolMotionSegment>) {
        self.close(oracle, out);
    }

    fn fits(&self, from: &Sample, to: &Sample) -> bool {
        let length = (to.part.translation - from.part.translation).length();
        length <= self.options.max_length_mm
            && rotation_deg(&from.part, &to.part) <= self.options.max_angle_deg
            && to.time.0 - from.time.0 <= self.options.max_segment_us
    }

    fn extend(&mut self, next: Sample, direction: SmallVec<[i8; 2]>) {
        if self.feed.is_none() {
            self.feed = Some(direction);
        }
        self.end = Some(next);
    }

    /// Emits a `Dwell` from the last sample to `time` (after closing the open segment).
    fn dwell_until(&mut self, time: SimTime, oracle: &mut dyn PoseOracle, out: &mut Vec<ToolMotionSegment>) {
        self.close(oracle, out);
        let Some(end) = self.end.as_ref() else { return };
        let mut later = end.clone();
        later.time = time;
        let from = end.clone();
        self.emit(&from, &later, 0.0, out);
        self.start = Some(later.clone());
        self.end = Some(later);
    }

    /// Cuts the interval `from → to` (longer than a bound) into equal pieces and emits them.
    fn cut(
        &mut self,
        from: &Sample,
        to: &Sample,
        oracle: &mut dyn PoseOracle,
        out: &mut Vec<ToolMotionSegment>,
    ) {
        let length = (to.part.translation - from.part.translation).length();
        #[allow(clippy::cast_precision_loss)]
        let duration_ratio = (to.time.0 - from.time.0) as f64 / self.options.max_segment_us.max(1) as f64;
        let ratios = [
            length / self.options.max_length_mm,
            rotation_deg(&from.part, &to.part) / self.options.max_angle_deg,
            duration_ratio,
        ];
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let wanted = ratios.iter().fold(1.0_f64, |m, r| m.max(r.ceil())).min(1e6) as u64;
        let pieces = wanted.clamp(1, (to.time.0 - from.time.0).max(1));
        let mut previous = from.clone();
        for i in 1..=pieces {
            #[allow(clippy::cast_precision_loss)]
            let next =
                if i == pieces { to.clone() } else { from.between(to, i as f64 / pieces as f64, oracle) };
            self.start = Some(previous);
            self.end = Some(next.clone());
            self.close(oracle, out);
            previous = next;
        }
        self.start = Some(to.clone());
        self.end = Some(to.clone());
        self.feed = None;
    }

    /// Emits the open segment (if it has motion or duration) and starts a new empty one at its end.
    fn close(&mut self, oracle: &mut dyn PoseOracle, out: &mut Vec<ToolMotionSegment>) {
        self.sleeve = Sleeve::default();
        let (Some(start), Some(end)) = (self.start.take(), self.end.clone()) else {
            self.start = self.end.clone();
            return;
        };
        self.feed = None;
        if start == end {
            self.start = Some(end);
            return;
        }
        self.emit_checked(&start, &end, 0, oracle, out);
        self.start = Some(end);
    }

    /// Emits `from → to`, halving it while the nonlinear deviation exceeds the bound.
    fn emit_checked(
        &mut self,
        from: &Sample,
        to: &Sample,
        depth: u32,
        oracle: &mut dyn PoseOracle,
        out: &mut Vec<ToolMotionSegment>,
    ) {
        if oracle.is_linear() || from.same_place(to) {
            self.emit(from, to, 0.0, out);
            return;
        }
        let deviation = [0.25, 0.5, 0.75]
            .iter()
            .map(|u| {
                let true_point = from.between(to, *u, oracle).part.translation;
                let chord_point = from.part.translation.lerp(to.part.translation, *u);
                (true_point - chord_point).length()
            })
            .fold(0.0_f64, f64::max);
        if deviation <= self.options.max_deviation_mm
            || depth >= self.options.max_split_depth
            || to.time.0 - from.time.0 < 2
        {
            self.emit(from, to, deviation, out);
            return;
        }
        let middle = from.between(to, 0.5, oracle);
        self.emit_checked(from, &middle, depth + 1, oracle, out);
        self.emit_checked(&middle, to, depth + 1, oracle, out);
    }

    fn emit(&mut self, from: &Sample, to: &Sample, deviation: f64, out: &mut Vec<ToolMotionSegment>) {
        #[allow(clippy::cast_precision_loss)]
        let seconds = (to.time.0 - from.time.0) as f64 * 1e-6;
        let extruder_rate_mm_s: SmallVec<[f32; 2]> = from
            .extruders
            .iter()
            .zip(&to.extruders)
            .map(|(a, b)| {
                #[allow(clippy::cast_possible_truncation)]
                let rate = if seconds > 0.0 { ((b - a) / seconds) as f32 } else { 0.0 };
                rate
            })
            .collect();
        let moving = !from.same_place(to);
        let active = self.state.spindle.target_rpm > 0.0
            || self.state.laser_power > 0.0
            || extruder_rate_mm_s.iter().any(|r| *r > 0.0);
        let kind = match (moving, active) {
            (false, _) => SegmentKind::Dwell,
            (true, true) => SegmentKind::Feed,
            (true, false) => SegmentKind::Rapid,
        };
        out.push(ToolMotionSegment {
            id: self.next_id,
            t0: from.time,
            t1: to.time,
            from: from.part,
            to: to.part,
            from_machine: from.machine,
            to_machine: to.machine,
            kind,
            tool: self.state.tool.clone(),
            assembly_id: self.state.assembly_id.clone(),
            spindle_rpm: spindle_rpm(&self.state.spindle, from.time),
            spindle_target_rpm: spindle_target_rpm(&self.state.spindle),
            spindle_turns: [self.state.spindle.turns_at(from.time), self.state.spindle.turns_at(to.time)],
            spindle_command_time: self.state.spindle.reference_time,
            spindle_counterclockwise: self.state.spindle.counterclockwise,
            extruder_rate_mm_s,
            laser_power: self.state.laser_power,
            pen_down: self.state.pen_down,
            extruder_delta_mm: from.extruders.iter().zip(&to.extruders).map(|(a, b)| b - a).collect(),
            hotend_c: self.thermal.hotend_c.clone(),
            bed_c: self.thermal.bed_c,
            max_deviation_mm: deviation,
        });
        self.next_id += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Linear;

    impl PoseOracle for Linear {
        fn is_linear(&self) -> bool {
            true
        }

        fn pose_at(&mut self, _: &[f64]) -> Option<(Isometry3, Isometry3)> {
            unreachable!("linear path")
        }
    }

    #[test]
    fn continuous_feed_spans_zero_steps_but_ends_at_travel_and_retraction() {
        let mut segmenter = Segmenter::new(SegmentationOptions::whole_moves());
        let mut out = Vec::new();
        let mut t = 0;
        for (x, feed, active) in [
            (0.0, 0.0, false),
            (0.1, 0.0, true),
            (0.2, 0.01, true),
            (0.3, 0.01, true),
            (0.4, 0.02, true),
            (0.5, 0.02, false),
            (0.5, 0.01, false),
        ] {
            let mut part = Isometry3::IDENTITY;
            part.translation.x = x;
            let sample = MotionSample {
                time: SimTime(t),
                part,
                machine: part,
                actuators: &[x],
                extruders: &[feed],
            };
            segmenter.push_with_feed(&sample, if active { &[0] } else { &[] }, &mut Linear, &mut out);
            t += 10_000;
        }
        segmenter.flush(&mut Linear, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].kind, SegmentKind::Feed);
        assert_eq!(out[1].kind, SegmentKind::Rapid);
        for (segment, expected) in out.iter().zip([0.02, 0.0, -0.01]) {
            assert!((segment.extruder_delta_mm[0] - expected).abs() < 1e-10);
        }
    }
}
