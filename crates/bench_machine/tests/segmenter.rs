//! Segmentation tests (plan 03 step 3.8): bounds, continuity, tool-state splits, dwell, nonlinear subdivision,
//! out-of-order clamping and determinism.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
mod support;

use bench_ingest::event::{BenchEvent, BenchEventKind, PwmChannel};
use bench_machine::peripherals::spindle::SpindleCurve;
use bench_machine::segmenter::{
    MotionSample, PoseOracle, SegmentKind, SegmentToolState, SegmentationOptions, Segmenter,
    ToolMotionSegment,
};
use bench_machine::{Machine, MachineOutput};
use bench_types::{ActuatorId, BoardId, Isometry3, NullLogger, PinIndex, SimTime};
use glam::DVec3;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use support::{close, template, Rng};

fn at(x: f64, y: f64) -> Isometry3 {
    Isometry3 { translation: DVec3::new(x, y, 0.0), ..Isometry3::IDENTITY }
}

/// Actuators are the tool's x and y: straight actuator motion is straight tool motion.
struct Line;

impl PoseOracle for Line {
    fn is_linear(&self) -> bool {
        true
    }

    fn pose_at(&mut self, a: &[f64]) -> Option<(Isometry3, Isometry3)> {
        Some((at(a[0], a[1]), at(a[0], a[1])))
    }
}

/// Test-only nonlinear stand-in: the tool follows `y = 10 · sin(a / 10)` for actuator `a`.
struct Sine;

impl Sine {
    fn point(a: f64) -> Isometry3 {
        at(a, 10.0 * (a / 10.0).sin())
    }
}

impl PoseOracle for Sine {
    fn is_linear(&self) -> bool {
        false
    }

    fn pose_at(&mut self, a: &[f64]) -> Option<(Isometry3, Isometry3)> {
        Some((Self::point(a[0]), Self::point(a[0])))
    }
}

fn push(
    s: &mut Segmenter,
    oracle: &mut dyn PoseOracle,
    time: u64,
    a: &[f64],
    out: &mut Vec<ToolMotionSegment>,
) {
    let (part, machine) = oracle.pose_at(a).expect("pose");
    s.push(&MotionSample { time: SimTime(time), part, machine, actuators: a, extruders: &[] }, oracle, out);
}

fn assert_continuous(segments: &[ToolMotionSegment]) {
    for pair in segments.windows(2) {
        assert_eq!(pair[0].to, pair[1].from, "shared endpoint {} -> {}", pair[0].id, pair[1].id);
        assert_eq!(pair[0].to_machine, pair[1].from_machine);
        assert_eq!(pair[0].t1, pair[1].t0);
        assert!(pair[0].t0 < pair[1].t0, "strictly increasing t0");
    }
    for s in segments {
        assert!(s.t1 >= s.t0, "no negative duration: {s:?}");
    }
}

#[test]
fn diagonal_move_respects_the_length_bound_and_keeps_the_path_length() {
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    // 3-4-5 diagonal of 50 mm at 100 mm/s, sampled every 37 µs (0.0037 mm per sample).
    let samples = 13_514_u64;
    for i in 0..=samples {
        let u = i as f64 / samples as f64;
        push(&mut s, &mut Line, i * 37, &[30.0 * u, 40.0 * u], &mut out);
    }
    s.flush(&mut Line, &mut out);
    let length: f64 = out.iter().map(|g| (g.to.translation - g.from.translation).length()).sum();
    assert!(close(length, 50.0, 1e-9), "{length}");
    assert!(out.iter().all(|g| (g.to.translation - g.from.translation).length() <= 0.5 + 1e-12));
    assert!(out.iter().all(|g| g.t1.0 - g.t0.0 <= 5_000));
    assert!(out.iter().all(|g| g.kind == SegmentKind::Rapid && close(g.max_deviation_mm, 0.0, 0.0)));
    assert!(out.len() >= 100, "{}", out.len());
    assert_continuous(&out);
}

#[test]
fn one_long_sample_interval_is_cut_into_pieces() {
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    push(&mut s, &mut Line, 0, &[0.0, 0.0], &mut out);
    push(&mut s, &mut Line, 1_000, &[2.0, 0.0], &mut out);
    s.flush(&mut Line, &mut out);
    assert_eq!(out.len(), 4);
    assert!(out.iter().all(|g| close((g.to.translation - g.from.translation).length(), 0.5, 1e-12)));
    assert_eq!(out[3].to, at(2.0, 0.0), "the last piece ends exactly on the sample");
    assert_continuous(&out);
}

#[test]
fn concatenated_segments_are_gapless_on_a_random_walk() {
    let mut rng = Rng::new(7);
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    let (mut x, mut y, mut time) = (0.0, 0.0, 0_u64);
    for _ in 0..5_000 {
        time += 1 + rng.next_u64() % 400;
        x += rng.range(-0.2, 0.3);
        y += rng.range(-0.3, 0.2);
        push(&mut s, &mut Line, time, &[x, y], &mut out);
    }
    s.flush(&mut Line, &mut out);
    assert_continuous(&out);
    assert_eq!(out.last().unwrap().to, at(x, y));
}

#[test]
fn a_tool_state_change_closes_the_segment_at_the_event_time() {
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    push(&mut s, &mut Line, 0, &[0.0, 0.0], &mut out);
    push(&mut s, &mut Line, 1_000, &[0.1, 0.0], &mut out);
    let spindle = SpindleCurve {
        target_rpm: 10_000.0,
        reference_rpm: 0.0,
        reference_time: SimTime(1_500),
        tau_us: 0.0,
        ..SpindleCurve::default()
    };
    s.set_tool_state(
        SimTime(1_500),
        SegmentToolState { spindle, ..SegmentToolState::default() },
        &mut Line,
        &mut out,
    );
    push(&mut s, &mut Line, 2_500, &[0.2, 0.0], &mut out);
    s.flush(&mut Line, &mut out);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!((out[0].t0, out[0].t1, out[0].kind), (SimTime(0), SimTime(1_500), SegmentKind::Rapid));
    assert_eq!(out[0].to, at(0.1, 0.0), "the tool did not move between the last sample and the event");
    assert!(close(f64::from(out[0].spindle_rpm), 0.0, 0.0));
    assert_eq!((out[1].t0, out[1].kind), (SimTime(1_500), SegmentKind::Feed));
    assert!(close(f64::from(out[1].spindle_rpm), 10_000.0, 0.0));
    assert_eq!((out[0].spindle_target_rpm, out[0].spindle_command_time), (0.0, SimTime(0)));
    assert_eq!((out[1].spindle_target_rpm, out[1].spindle_command_time), (10_000.0, SimTime(1_500)));
    assert_continuous(&out);
}

#[test]
fn spindle_on_mid_move_splits_the_machine_segments() {
    let mut m = Machine::new(Arc::new(template("mill_3axis_300")), &[], Arc::new(NullLogger)).unwrap();
    let board = BoardId::from_index(0);
    let event =
        |time: u64, kind| BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind };
    let mut segments = Vec::new();
    let mut collect = |out: &[MachineOutput]| {
        segments.extend(out.iter().filter_map(|o| match o {
            MachineOutput::Segment(s) => Some((**s).clone()),
            _ => None,
        }));
    };
    let step = |time| event(time, BenchEventKind::Step { actuator: ActuatorId(0), positive: true });
    for i in 1..=400 {
        collect(m.apply(&board, &step(i * 10)));
    }
    // PI4! low enables the spindle at t = 4005; the duty sets 12 000 rpm at t = 4006.
    collect(
        m.apply(&board, &event(4_005, BenchEventKind::PinLevel { pin: PinIndex(8 * 16 + 4), level: false })),
    );
    let duty = BenchEventKind::Duty { channel: PwmChannel(1), duty: 0.5, frequency_hz: 1000 };
    collect(m.apply(&board, &event(4_006, duty)));
    for i in 401..=800 {
        collect(m.apply(&board, &step(i * 10)));
    }
    collect(m.flush_motion());
    assert_continuous(&segments);
    let split = segments.iter().position(|s| s.t0 >= SimTime(4_006)).expect("a segment after the duty");
    assert_eq!(segments[split - 1].t1, SimTime(4_006));
    assert!(segments[..split].iter().all(|s| close(f64::from(s.spindle_rpm), 0.0, 0.0)));
    let tau_us = 400_000.0;
    for s in &segments[split..] {
        let expected = 12_000.0 * (1.0 - (-((s.t0.0 - 4_006) as f64) / tau_us).exp());
        assert!(close(f64::from(s.spindle_rpm), expected, 1e-2), "{} vs {expected}", s.spindle_rpm);
        assert_eq!(s.kind, SegmentKind::Feed);
    }
    assert!(close(m.state().axis_positions[0], 152.0, 1e-12));
    assert_eq!(segments.last().unwrap().to, m.state().tool_in_part, "the last segment ends at the tool");
}

#[test]
fn a_long_pause_yields_a_dwell_and_a_short_one_does_not() {
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    push(&mut s, &mut Line, 0, &[0.0, 0.0], &mut out);
    push(&mut s, &mut Line, 1_000, &[0.1, 0.0], &mut out);
    push(&mut s, &mut Line, 11_000, &[0.2, 0.0], &mut out);
    assert!(out.iter().all(|g| g.kind != SegmentKind::Dwell), "a 10 ms pause is absorbed");
    s.advance(SimTime(111_000), &mut Line, &mut out);
    push(&mut s, &mut Line, 112_000, &[0.3, 0.0], &mut out);
    s.flush(&mut Line, &mut out);
    let dwells: Vec<&ToolMotionSegment> = out.iter().filter(|g| g.kind == SegmentKind::Dwell).collect();
    assert_eq!(dwells.len(), 1, "{out:?}");
    assert_eq!((dwells[0].t0, dwells[0].t1), (SimTime(11_000), SimTime(111_000)));
    assert_eq!(dwells[0].from, dwells[0].to);
    assert_continuous(&out);
}

#[test]
fn nonlinear_kinematics_are_subdivided_within_the_deviation_bound() {
    let options = SegmentationOptions {
        max_length_mm: 50.0,
        max_segment_us: 1_000_000,
        ..SegmentationOptions::default()
    };
    let mut s = Segmenter::new(options);
    let mut out = Vec::new();
    push(&mut s, &mut Sine, 0, &[0.0], &mut out);
    push(&mut s, &mut Sine, 10_000, &[8.0], &mut out);
    s.flush(&mut Sine, &mut out);
    assert!(out.len() > 2, "subdivided: {}", out.len());
    assert_continuous(&out);
    for g in &out {
        let (a0, a1) = (g.from.translation.x, g.to.translation.x);
        for k in 0..=100 {
            let a = a0 + (a1 - a0) * f64::from(k) / 100.0;
            let truth = Sine::point(a).translation;
            // Distance from the true point to the chord's line.
            let chord = g.to.translation - g.from.translation;
            let d = (truth - g.from.translation).cross(chord).length() / chord.length();
            assert!(d <= 0.01 + 1e-9, "deviation {d} at a = {a}");
        }
        assert!(g.max_deviation_mm <= 0.01);
    }
}

#[test]
fn out_of_order_times_are_clamped() {
    let mut rng = Rng::new(3);
    for seed in 0..50 {
        let mut s = Segmenter::new(SegmentationOptions::default());
        let mut out = Vec::new();
        let mut time = 1_000_i64;
        for i in 0..400 {
            time += (rng.next_u64() % 3_000) as i64 - 1_000;
            let t = time.max(0) as u64;
            push(&mut s, &mut Line, t, &[f64::from(i) * 0.05, rng.range(0.0, 1.0)], &mut out);
            if rng.unit() < 0.05 {
                s.advance(SimTime(t + rng.next_u64() % 50_000), &mut Line, &mut out);
            }
        }
        s.flush(&mut Line, &mut out);
        for pair in out.windows(2) {
            assert_eq!(pair[0].to, pair[1].from, "seed {seed}");
            assert!(pair[0].t1 <= pair[1].t0, "seed {seed}");
        }
        assert!(out.iter().all(|g| g.t1 >= g.t0), "seed {seed}");
    }
}

fn run_and_hash() -> u64 {
    let mut rng = Rng::new(11);
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    let mut time = 0;
    for i in 0..3_000 {
        time += 1 + rng.next_u64() % 2_000;
        push(&mut s, &mut Sine, time, &[f64::from(i) * 0.01 + rng.range(0.0, 0.01)], &mut out);
    }
    s.flush(&mut Sine, &mut out);
    let mut hasher = DefaultHasher::new();
    for g in &out {
        (g.id, g.t0, g.t1).hash(&mut hasher);
        for v in [g.from.translation, g.to.translation] {
            v.to_array().map(f64::to_bits).hash(&mut hasher);
        }
        g.max_deviation_mm.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

#[test]
fn the_same_events_give_identical_segments() {
    assert_eq!(run_and_hash(), run_and_hash());
}

#[test]
fn a_sharp_corner_is_not_cut() {
    let mut s = Segmenter::new(SegmentationOptions::default());
    let mut out = Vec::new();
    // 0.2 mm along x then 0.2 mm along y in 0.0125 mm steps: shorter than one segment, but not straight.
    for i in 0..=32u32 {
        let (x, y) = (f64::from(i.min(16)) * 0.0125, f64::from(i.saturating_sub(16)) * 0.0125);
        push(&mut s, &mut Line, u64::from(i) * 50, &[x, y], &mut out);
    }
    s.flush(&mut Line, &mut out);
    let corner = DVec3::new(0.2, 0.0, 0.0);
    let nearest = out.iter().map(|s| (s.to.translation - corner).length()).fold(f64::INFINITY, f64::min);
    assert!(nearest <= 0.03 + 1e-9, "a segment ends within the corner tolerance: {nearest}");
}
