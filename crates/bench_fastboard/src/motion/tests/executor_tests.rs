//! Executor: start rule, piece invariants, stops and position resets.

use super::{block_span, cartesian, close, line, run_to_idle, steps_of};
use crate::motion::{MotionOutput, MAX_PIECE_US, QUEUE_DELAY_US};

#[test]
fn queue_waits_for_the_start_delay() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 7);
    let mut out = Vec::new();
    m.advance(50_000, &mut out);
    assert!(out.is_empty());
    assert_eq!(m.next_change_us(50_000), Some(QUEUE_DELAY_US));
    m.advance(QUEUE_DELAY_US, &mut out);
    assert_eq!(out, vec![MotionOutput::BlockStarted { at_us: QUEUE_DELAY_US, tag: 7 }]);
    assert!(m.next_change_us(QUEUE_DELAY_US).is_some_and(|t| t > QUEUE_DELAY_US));
}

#[test]
fn force_start_starts_now_and_does_not_latch() {
    let mut m = cartesian("");
    m.force_start();
    let mut out = Vec::new();
    m.advance(10_000, &mut out);
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1);
    // The earlier force_start on an empty queue does not count: the delay runs from 10 ms.
    assert_eq!(m.next_change_us(10_000), Some(10_000 + QUEUE_DELAY_US));
    m.force_start();
    assert_eq!(m.next_change_us(10_000), Some(10_001));
    m.advance(10_000, &mut out);
    assert_eq!(out, vec![MotionOutput::BlockStarted { at_us: 10_000, tag: 1 }]);
}

#[test]
fn triangle_block_duration_and_steps() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1);
    let outputs = run_to_idle(&mut m, 10_000);
    let (start, end) = block_span(&outputs, 1);
    assert_eq!(start, QUEUE_DELAY_US);
    // The planned triangle lasts 2·sqrt(10/100) s = 632456 µs, but the firmware's step ticker ends the block on the
    // tick after the 800th step, 2.1 ms earlier (tick-by-tick port in `ticks_tests`).
    assert_eq!(end - start, 630_320);
    assert_eq!(steps_of(&outputs, 1), [800, 0, 0, 0, 0, 0]);
    assert_eq!(m.executed_steps(), [800, 0, 0, 0, 0, 0]);
    close(m.executed_position()[0], 10.0, 1e-9);
}

#[test]
fn piece_invariants_with_odd_advance_steps() {
    let mut m = cartesian("[motion control]\ndefault_acceleration = 500\n");
    let moves: [[f64; 3]; 4] = [[10.0, 5.0, 0.0], [12.0, -3.0, 1.0], [0.0, 0.0, 0.0], [0.5, 0.25, 0.0]];
    for (tag, target) in moves.iter().enumerate() {
        line(&mut m, target, 40.0, tag as u64);
    }
    let outputs = run_to_idle(&mut m, 7_333);
    let expected: [[i64; 3]; 4] = [[800, 400, 0], [160, -640, 80], [-960, 240, -80], [40, 20, 0]];
    let mut last_end = 0;
    let mut previous_until: u64 = 0;
    for (until, o) in &outputs {
        let at = match o {
            MotionOutput::Piece { start_us, piece, .. } => {
                assert!(piece.duration_us >= 1 && u64::from(piece.duration_us) <= MAX_PIECE_US);
                let end = start_us + u64::from(piece.duration_us);
                assert!(end <= *until, "piece past until");
                assert!((0.0..=2.0).contains(&piece.shape));
                last_end = end;
                *start_us
            }
            MotionOutput::BlockStarted { at_us, .. } | MotionOutput::BlockFinished { at_us, .. } => *at_us,
        };
        assert!(at <= *until && at >= previous_until.saturating_sub(7_333));
        previous_until = *until;
    }
    for (tag, steps) in expected.iter().enumerate() {
        let tag = tag as u64;
        let sum = steps_of(&outputs, tag);
        assert_eq!(&sum[..3], steps, "steps of move {tag}");
        // Monotonic: no delta against the block direction.
        let mut duration = 0_u64;
        let mut cursor = None;
        for (_, o) in &outputs {
            if let MotionOutput::Piece { start_us, piece, tag: t, .. } = o {
                if *t != tag {
                    continue;
                }
                for (d, s) in piece.deltas.iter().zip(steps) {
                    assert!(i64::from(*d) * s.signum() >= 0, "delta against direction");
                }
                if let Some(c) = cursor {
                    assert_eq!(*start_us, c, "pieces of a block are contiguous");
                }
                cursor = Some(start_us + u64::from(piece.duration_us));
                duration += u64::from(piece.duration_us);
            }
        }
        let (start, end) = block_span(&outputs, tag);
        assert_eq!(duration, end - start, "durations add up to the block time of move {tag}");
    }
    assert!(last_end > 0);
    assert_eq!(m.executed_steps(), [40, 20, 0, 0, 0, 0]);
}

#[test]
fn stop_now_resyncs_milestone_from_executed_steps() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1);
    line(&mut m, &[20.0, 0.0, 0.0], 100.0, 2);
    let mut out = Vec::new();
    m.advance(QUEUE_DELAY_US + 150_000, &mut out);
    m.stop_now();
    let done = m.executed_steps()[0];
    assert!(done > 0 && done < 800, "{done}");
    assert!(m.is_idle());
    assert_eq!(m.queued_blocks(), 0);
    close(m.milestone()[0], done as f64 / 80.0, 1e-5);
    close(m.executed_position()[0], done as f64 / 80.0, 1e-5);
    // Motion continues from the stop point.
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 3);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 3)[0], 800 - done);
    assert_eq!(m.executed_steps()[0], 800);
}

#[test]
fn stop_actuators_freezes_one_axis() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 10.0, 0.0], 50.0, 1);
    line(&mut m, &[20.0, 20.0, 0.0], 50.0, 2);
    let mut out = Vec::new();
    m.advance(QUEUE_DELAY_US + 200_000, &mut out);
    m.stop_actuators(0b001);
    let frozen = m.executed_steps()[0];
    assert!(frozen > 0 && frozen < 800);
    run_to_idle(&mut m, 10_000);
    assert_eq!(m.executed_steps()[0], frozen);
    assert_eq!(m.executed_steps()[1], 1600);
}

#[test]
fn stop_actuators_on_every_axis_finishes_the_block() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 50.0, 1);
    let mut out = Vec::new();
    m.advance(QUEUE_DELAY_US + 100_000, &mut out);
    m.stop_actuators(0b111);
    let now = m.now_us();
    assert_eq!(m.next_change_us(now), Some(now + 1));
    out.clear();
    m.advance(now + 1, &mut out);
    assert!(matches!(out[0], MotionOutput::BlockFinished { at_us, tag: 1 } if at_us == now));
    assert!(m.is_idle());
}

#[test]
fn reset_axis_position_moves_milestone_and_counters() {
    let mut m = cartesian("");
    m.reset_axis_position(&[(0, 5.0), (2, -1.0)]);
    assert_eq!(m.milestone(), &[5.0, 0.0, -1.0]);
    assert_eq!(m.executed_steps()[..3], [400, 0, -80]);
    line(&mut m, &[10.0, 0.0, -1.0], 50.0, 1);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 1)[0], 400);
    close(m.executed_position()[0], 10.0, 1e-9);
    m.reset_actuator_position(&[(1, 2.5)]);
    assert_eq!(m.executed_steps()[1], 200);
    close(m.milestone()[1], 2.5, 1e-9);
}

#[test]
fn aux_axis_scale_rescales_milestone() {
    let mut m = cartesian("[actuator]\ndelta.steps_per_mm = 100\n");
    m.reset_axis_position(&[(3, 10.0)]);
    assert_eq!(m.executed_steps()[3], 1000);
    m.set_axis_scale(3, 2.0);
    assert_eq!(m.executed_steps()[3], 2000);
    line(&mut m, &[0.0, 0.0, 0.0, 11.0], 50.0, 1);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 1)[3], 200);
    close(m.executed_position()[3], 11.0, 1e-6);
}

#[test]
fn backlash_adds_steps_on_reversal_and_keeps_the_counter() {
    // 0.1 mm at 80 steps/mm = 8 extra steps on each change of direction (not on the first move).
    let mut m = cartesian("[motion control]\nbacklash_enable = true\n[actuator]\nalpha.backlash_mm = 0.1\n");
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1);
    line(&mut m, &[5.0, 0.0, 0.0], 100.0, 2);
    line(&mut m, &[6.0, 0.0, 0.0], 100.0, 3);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 1)[0], 800);
    assert_eq!(steps_of(&outputs, 2)[0], -408);
    assert_eq!(steps_of(&outputs, 3)[0], 88);
    assert_eq!(m.executed_steps()[0], 480);
}

#[test]
fn backlash_off_tracks_direction_without_extra_steps() {
    let mut m = cartesian("[actuator]\nalpha.backlash_mm = 0.1\n");
    line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1);
    line(&mut m, &[5.0, 0.0, 0.0], 100.0, 2);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 2)[0], -400);
    // M425 P1 now: the next reversal compensates.
    m.set_backlash_enabled(true);
    line(&mut m, &[6.0, 0.0, 0.0], 100.0, 3);
    let outputs = run_to_idle(&mut m, 10_000);
    assert_eq!(steps_of(&outputs, 3)[0], 88);
    assert_eq!(m.executed_steps()[0], 480);
    assert!((m.backlash().1[0] - 0.1).abs() < 1e-6);
}
