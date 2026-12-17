//! Planner numbers: trapezoids, junction speeds, rate and acceleration limits, queue capacity.

use super::{cartesian, close, line, merged, motion, CARTESIAN};
use crate::motion::{LineRequest, MotionOutput, MoveError, QUEUE_CAPACITY};

#[test]
fn triangle_trapezoid_matches_hand_computation() {
    // X10 at 100 mm/s, 80 steps/mm, 100 mm/s²: never reaches cruise, peak sqrt(100·10) = 31.62 mm/s.
    let mut m = cartesian("");
    assert!(line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1));
    let b = &m.state().planner.queue[0];
    assert_eq!(b.steps[0], 800);
    assert_eq!(b.steps_event_count, 800);
    close(f64::from(b.nominal_rate), 8000.0, 1e-3);
    // Accelerating half: t = sqrt(10/100) = 0.31623 s = 63245.6 ticks at 200 kHz.
    close(f64::from(b.accelerate_until), 63245.0, 3.0);
    close(f64::from(b.total_move_ticks), 126_491.0, 3.0);
    assert!(b.decelerate_after >= b.accelerate_until && b.decelerate_after - b.accelerate_until <= 2);
    close(f64::from(b.maximum_rate), 2529.8, 1.0);
    close(f64::from(b.initial_rate), 0.0, 1e-6);
}

#[test]
fn plateau_trapezoid_matches_hand_computation() {
    // X100 at 50 mm/s with 1000 mm/s²: 50 ms accelerating (1.25 mm), 1.95 s cruise, 50 ms decelerating.
    let mut m = cartesian("[motion control]\ndefault_acceleration = 1000\n");
    assert!(line(&mut m, &[100.0, 0.0, 0.0], 50.0, 1));
    let b = &m.state().planner.queue[0];
    close(f64::from(b.accelerate_until), 10_000.0, 1.0);
    close(f64::from(b.decelerate_after), 400_000.0, 1.0);
    close(f64::from(b.total_move_ticks), 410_000.0, 1.0);
    close(f64::from(b.maximum_rate), 4000.0, 1e-2);
}

#[test]
fn right_angle_junction_speed() {
    // 90° corner, junction deviation 0.05, 100 mm/s²: sqrt(100·0.05·sin/(1 - sin)) with sin = sqrt(0.5).
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 50.0, 1);
    line(&mut m, &[10.0, 10.0, 0.0], 50.0, 2);
    let q = &m.state().planner.queue;
    let s = 0.5_f64.sqrt();
    let expected = (100.0 * 0.05 * s / (1.0 - s)).sqrt();
    close(f64::from(q[1].max_entry_speed), expected, 1e-3);
    close(f64::from(q[1].entry_speed), expected, 1e-3);
    close(expected, 3.4744, 1e-4);
    close(f64::from(q[0].entry_speed), 0.0, 1e-9);
}

#[test]
fn straight_junction_keeps_full_speed() {
    let mut m = cartesian("");
    line(&mut m, &[10.0, 0.0, 0.0], 20.0, 1);
    line(&mut m, &[20.0, 0.0, 0.0], 20.0, 2);
    let q = &m.state().planner.queue;
    // Collinear: the junction allows the nominal speed; the second block can still stop from 20 mm/s in 10 mm.
    close(f64::from(q[1].entry_speed), 20.0, 1e-3);
}

#[test]
fn axis_and_actuator_limits_reduce_the_rate() {
    // Z capped at 300 mm/min = 5 mm/s by default.
    let mut m = motion(&CARTESIAN.replace("z_axis_max_speed = 60000\n", ""));
    line(&mut m, &[0.0, 0.0, 1.0], 50.0, 1);
    close(f64::from(m.state().planner.queue[0].nominal_speed), 5.0, 1e-5);
    // Actuator max rate 600 mm/min = 10 mm/s on alpha.
    let mut m = cartesian("[actuator]\nalpha.max_rate = 600\n");
    line(&mut m, &[10.0, 0.0, 0.0], 50.0, 1);
    close(f64::from(m.state().planner.queue[0].nominal_speed), 10.0, 1e-4);
}

#[test]
fn extruder_only_move_uses_actuator_rate_and_acceleration() {
    let mut m =
        cartesian("[actuator]\ndelta.steps_per_mm = 100\ndelta.max_rate = 600\ndelta.acceleration = 500\n");
    assert_eq!(m.axis_count(), 4);
    assert!(line(&mut m, &[0.0, 0.0, 0.0, 10.0], 50.0, 1));
    let b = &m.state().planner.queue[0];
    assert_eq!(b.steps, [0, 0, 0, 1000, 0, 0]);
    close(f64::from(b.nominal_speed), 10.0, 1e-5);
    close(f64::from(b.acceleration), 500.0, 1e-5);
    close(m.milestone()[3], 10.0, 1e-9);
}

#[test]
fn feed_rate_errors_and_empty_moves() {
    let mut m = cartesian("");
    let mut request =
        LineRequest { target: vec![10.0], rate_mm_s: 0.0, seek: false, no_segmentation: false, tag: 1 };
    assert_eq!(m.append_line(&request), Err(MoveError::FeedRate("Undefined feed rate")));
    request.rate_mm_s = -1.0;
    assert_eq!(m.append_line(&request), Err(MoveError::FeedRate("feed rate < 0")));
    // delta_move ignores a bad rate silently.
    request.no_segmentation = true;
    assert_eq!(m.append_line(&request), Ok(false));
    // A move below the step resolution of the milestone check queues nothing.
    request.no_segmentation = false;
    request.rate_mm_s = 10.0;
    request.target = vec![0.00001, 0.0, 0.0];
    assert_eq!(m.append_line(&request), Ok(false));
    assert!(m.is_idle());
    // A move that rounds to no steps is accepted (milestone moves) but queues no block.
    request.target = vec![0.001, 0.0, 0.0];
    assert_eq!(m.append_line(&request), Ok(true));
    assert_eq!(m.queued_blocks(), 0);
    close(m.milestone()[0], 0.001, 1e-7);
}

#[test]
fn queue_capacity_and_pending_milestones() {
    let mut m = cartesian("");
    for i in 0..40_u64 {
        let x = if i % 2 == 0 { 1.0 } else { 0.0 };
        assert!(line(&mut m, &[x, 0.0, 0.0], 50.0, i));
    }
    assert_eq!(m.queued_blocks(), QUEUE_CAPACITY);
    assert_eq!(m.pending_milestones(), 9);
    assert!(!m.is_idle());
    // A full queue starts at once; when the first block finishes one pending milestone moves in.
    let mut out = Vec::new();
    let mut now = 0;
    while !out.iter().any(|o| matches!(o, MotionOutput::BlockFinished { .. })) {
        now += 1000;
        m.advance(now, &mut out);
        assert!(now < 10_000_000);
    }
    assert!(matches!(out[0], MotionOutput::BlockStarted { at_us: 0, tag: 0 }));
    assert_eq!(m.queued_blocks(), QUEUE_CAPACITY);
    assert_eq!(m.pending_milestones(), 8);
    let outputs = super::run_to_idle(&mut m, 5000);
    assert!(!outputs.is_empty());
    assert_eq!(m.executed_steps(), [0; 6]);
    assert_eq!(m.pending_milestones(), 0);
}

#[test]
fn settings_report_and_setters() {
    let mut m = cartesian("[planner]\nz_junction_deviation = 0.01\n");
    m.set_steps_per_mm(0, 100.0);
    m.set_acceleration(250.0);
    m.set_junction(Some(0.02), Some(-2.0), Some(1.5));
    m.set_actuator_acceleration(1, Some(300.0));
    m.set_max_rate(0, 100.0);
    let r = m.settings_report();
    assert_eq!(r.steps_per_mm, vec![100.0, 80.0, 80.0]);
    close(r.acceleration, 250.0, 1e-9);
    assert_eq!(r.actuator_acceleration, vec![None, Some(300.0), None]);
    close(r.junction.0, 0.02, 1e-7);
    close(r.junction.1, -1.0, 1e-9);
    close(r.junction.2, 1.5, 1e-9);
    close(r.axis_max_speed[0], 100.0, 1e-5);
    close(r.axis_max_speed[2], 1000.0, 1e-3);
    close(r.actuator_max_rate[0], 500.0, 1e-3);
    assert_eq!(r.is_extruder, vec![false; 3]);
    assert!(r.arm_options.is_empty());
    close(r.max_speed, 0.0, 0.0);
    assert!(!m.is_delta());
    // M92 keeps the position: the step counter is rescaled.
    let mut m = cartesian("");
    m.reset_axis_position(&[(0, 5.0)]);
    m.set_steps_per_mm(0, 100.0);
    assert_eq!(m.executed_steps()[0], 500);
}

#[test]
fn extruder_actuators_and_delta_report() {
    let m = cartesian(
        "[actuator]\ndelta.steps_per_mm = 100\nepsilon.steps_per_mm = 100\n\
         [extruder]\nhotend.enable = true\nhotend2.enable = true\nhotend2.tool_id = 1\n",
    );
    assert_eq!(m.settings_report().is_extruder, vec![false, false, false, true, true]);
    assert!(m.actuator_is_extruder(4) && !m.actuator_is_extruder(2) && !m.actuator_is_extruder(9));
    let m = motion(&merged(super::CARTESIAN, "[motion control]\narm_solution = linear_delta\n"));
    assert!(m.is_delta());
    let r = m.settings_report();
    assert_eq!(r.arm_options, vec![('L', 250.0), ('R', 124.0)]);
    close(r.delta_segments_per_second, 100.0, 0.0);
    close(r.mm_per_line_segment, 0.0, 0.0);
}
