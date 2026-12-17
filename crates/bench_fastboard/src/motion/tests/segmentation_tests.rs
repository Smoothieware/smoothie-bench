//! Line and arc segmentation.

use super::{cartesian, close, line, merged, motion, run_to_idle};
use crate::motion::{ArcPlane, ArcRequest, LineRequest, MoveError};

/// Linear delta with 100 steps/mm on each tower.
const DELTA: &str = "[motion control]\n\
arm_solution = linear_delta\n\
[linear delta]\n\
arm_length = 250\n\
arm_radius = 124\n\
[actuator]\n\
alpha.steps_per_mm = 100\n\
beta.steps_per_mm = 100\n\
gamma.steps_per_mm = 100\n";

fn arc(target: [f64; 3], offset: [f64; 2], radius: f64, clockwise: bool, plane: ArcPlane) -> ArcRequest {
    ArcRequest { target: target.to_vec(), offset, radius, clockwise, plane, rate_mm_s: 10.0, tag: 1 }
}

#[test]
fn delta_line_is_cut_at_segments_per_second() {
    // X10 at 100 mm/s = 0.1 s at 100 segments/s: 10 blocks.
    let mut m = motion(DELTA);
    assert!(line(&mut m, &[10.0, 0.0, 0.0], 100.0, 1));
    assert_eq!(m.queued_blocks() + m.pending_milestones(), 10);
    assert_eq!(m.milestone(), &[10.0, 0.0, 0.0]);
    run_to_idle(&mut m, 10_000);
    let p = m.executed_position();
    close(p[0], 10.0, 0.02);
    close(p[1], 0.0, 0.02);
    close(p[2], 0.0, 0.02);
}

#[test]
fn delta_illegal_move_halts_with_firmware_text() {
    let mut m = motion(DELTA);
    let request = LineRequest {
        target: vec![400.0, 0.0, 0.0],
        rate_mm_s: 100.0,
        seek: false,
        no_segmentation: true,
        tag: 1,
    };
    assert_eq!(
        m.append_line(&request),
        Err(MoveError::IllegalMove("ERROR: LinearDelta illegal move. HALTED".into()))
    );
    assert_eq!(m.milestone(), &[0.0, 0.0, 0.0]);
}

#[test]
fn cartesian_mm_per_line_segment_and_z_rule() {
    let mut m = cartesian("[motion control]\nmm_per_line_segment = 1\n");
    line(&mut m, &[10.0, 0.0, 0.0], 50.0, 1);
    assert_eq!(m.queued_blocks() + m.pending_milestones(), 10);
    let mut m = cartesian("[motion control]\nmm_per_line_segment = 1\nsegment_z_moves = false\n");
    line(&mut m, &[0.0, 0.0, 5.0], 50.0, 1);
    assert_eq!(m.queued_blocks(), 1);
    // No segmentation configured: one block.
    let mut m = cartesian("");
    line(&mut m, &[10.0, 10.0, 0.0], 50.0, 1);
    assert_eq!(m.queued_blocks(), 1);
}

#[test]
fn full_circle_arc_segment_count_and_exact_end() {
    // r = 10, max arc error 0.01: segment 2·sqrt(0.01·(20 - 0.01)) = 0.8942 mm, 2π·10 / 0.8942 -> 71.
    let mut m = cartesian("");
    assert_eq!(m.append_arc(&arc([0.0, 0.0, 0.0], [10.0, 0.0], 10.0, false, ArcPlane::Xy)), Ok(true));
    assert_eq!(m.queued_blocks() + m.pending_milestones(), 71);
    assert_eq!(m.milestone(), &[0.0, 0.0, 0.0]);
    run_to_idle(&mut m, 10_000);
    assert_eq!(m.executed_steps(), [0; 6]);
}

#[test]
fn quarter_arc_ends_exactly_on_target() {
    let mut m = cartesian("");
    // Clockwise from (0,0) around (10,0) to (10,10): a quarter turn.
    assert_eq!(m.append_arc(&arc([10.0, 10.0, 2.0], [10.0, 0.0], 10.0, true, ArcPlane::Xy)), Ok(true));
    let segments = m.queued_blocks() + m.pending_milestones();
    // π/2·10 = 15.71 mm (with 2 mm of helix) / 0.8942 mm -> 18 segments.
    assert_eq!(segments, 18);
    run_to_idle(&mut m, 10_000);
    assert_eq!(m.executed_steps()[..3], [800, 800, 160]);
    // G18 (X Z) arc: offsets are (I, K).
    let mut m = cartesian("");
    assert_eq!(m.append_arc(&arc([10.0, 0.0, 10.0], [10.0, 0.0], 10.0, true, ArcPlane::Zx)), Ok(true));
    run_to_idle(&mut m, 10_000);
    assert_eq!(m.executed_steps()[..3], [800, 0, 800]);
}

#[test]
fn arc_rejects_bad_feed_rate() {
    let mut m = cartesian("");
    let mut request = arc([10.0, 10.0, 0.0], [10.0, 0.0], 10.0, true, ArcPlane::Xy);
    request.rate_mm_s = 0.0;
    assert_eq!(m.append_arc(&request), Err(MoveError::FeedRate("Undefined feed rate")));
}

#[test]
fn merged_config_keeps_one_block_per_section() {
    let text = merged("[a]\nx = 1\n[b]\ny = 2\n", "[a]\nz = 3\n[c]\nw = 4\n");
    assert_eq!(text, "[a]\nx = 1\nz = 3\n[b]\ny = 2\n[c]\nw = 4\n");
}
