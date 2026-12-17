//! Feed hold: ramp down, hold, resume.

use super::{cartesian, close, line, run_to_idle};
use crate::motion::MotionOutput;

#[test]
fn feed_hold_ramps_down_holds_and_resumes() {
    // X100 at 50 mm/s, 1000 mm/s²: the hold ramp lasts floor(50·1000/1000) = 50 ms.
    let mut m = cartesian("[motion control]\ndefault_acceleration = 1000\n");
    line(&mut m, &[100.0, 0.0, 0.0], 50.0, 1);
    m.force_start();
    let mut out = Vec::new();
    m.advance(500_000, &mut out);
    m.set_feed_hold(true);
    assert!(m.feed_hold());
    out.clear();
    m.advance(560_000, &mut out);
    // Speeds fall during the ramp.
    let ratios: Vec<f32> = out
        .iter()
        .filter_map(|o| match o {
            MotionOutput::Piece { speed_ratio, .. } => Some(speed_ratio.1),
            _ => None,
        })
        .collect();
    assert!(ratios.len() >= 50);
    assert!(ratios.windows(2).all(|w| w[1] <= w[0] + 1e-6));
    // The last 1 ms ramp step runs at k = 1 - 49·(1 - 0.005)/50 = 0.025.
    assert!(*ratios.last().unwrap_or(&1.0) < 0.03);
    // Held: nothing changes and time passes without motion.
    assert_eq!(m.next_change_us(560_000), None);
    let held = m.executed_steps();
    out.clear();
    m.advance(900_000, &mut out);
    assert!(out.is_empty());
    assert_eq!(m.executed_steps(), held);
    // Resume and finish the move.
    m.set_feed_hold(false);
    assert!(!m.feed_hold(), "the resume ramp is not a hold");
    let outputs = run_to_idle(&mut m, 10_000);
    assert!(!m.feed_hold());
    assert_eq!(m.executed_steps()[0], 8000);
    let end = outputs
        .iter()
        .find_map(|(_, o)| match o {
            MotionOutput::BlockFinished { at_us, .. } => Some(*at_us),
            _ => None,
        })
        .unwrap_or(0);
    // 2.05 s of motion, held from 550 ms to 900 ms, and each 50 ms ramp loses about half its time.
    close(end as f64, 2_050_000.0 + 350_000.0 + 50_000.0, 10_000.0);
}

#[test]
fn feed_hold_requested_while_idle_takes_effect_on_the_next_block() {
    let mut m = cartesian("[motion control]\ndefault_acceleration = 1000\n");
    m.set_feed_hold(true);
    assert!(m.feed_hold());
    line(&mut m, &[10.0, 0.0, 0.0], 50.0, 1);
    m.force_start();
    let mut out = Vec::new();
    m.advance(200_000, &mut out);
    let moved = m.executed_steps()[0];
    assert!(moved < 800, "the block ramps down at once");
    assert_eq!(m.next_change_us(200_000), None);
    m.set_feed_hold(false);
    run_to_idle(&mut m, 10_000);
    assert_eq!(m.executed_steps()[0], 800);
}
