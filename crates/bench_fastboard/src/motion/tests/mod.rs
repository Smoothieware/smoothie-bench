//! Motion tests: numbers are checked against hand computations from the firmware formulas.

mod executor_tests;
mod hold_tests;
mod kinematics_tests;
mod planner_tests;
mod segmentation_tests;

use super::{LineRequest, Motion, MotionOutput, MoveTag};
use bench_config::smoothie::reader::ConfigDocument;

/// Three Cartesian actuators at 80 steps/mm, fast Z, default acceleration 100 mm/s², plus `extra` lines.
pub(super) const CARTESIAN: &str = "[motion control]\n\
arm_solution = cartesian\n\
z_axis_max_speed = 60000\n\
[actuator]\n\
alpha.steps_per_mm = 80\n\
beta.steps_per_mm = 80\n\
gamma.steps_per_mm = 80\n";

/// Builds a motion system from config text.
pub(super) fn motion(text: &str) -> Motion {
    Motion::from_config(&ConfigDocument::parse_str(text)).expect("motion config")
}

/// Merges `extra` (text with `[section]` headers) into `base`: the firmware only reads the first run of a
/// section, so extra keys are appended to the matching base section instead of a second block.
pub(super) fn merged(base: &str, extra: &str) -> String {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for text in [base, extra] {
        let mut current = String::new();
        for raw in text.lines() {
            let l = raw.trim();
            if l.is_empty() {
                continue;
            }
            if let Some(name) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                current = name.to_owned();
                if !sections.iter().any(|(n, _)| *n == current) {
                    sections.push((current.clone(), Vec::new()));
                }
            } else if let Some((_, lines)) = sections.iter_mut().find(|(n, _)| *n == current) {
                lines.push(l.to_owned());
            }
        }
    }
    let mut text = String::new();
    for (name, lines) in &sections {
        text.push('[');
        text.push_str(name);
        text.push_str("]\n");
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
    }
    text
}

/// The Cartesian test machine with `extra` sections merged in.
pub(super) fn cartesian(extra: &str) -> Motion {
    motion(&merged(CARTESIAN, extra))
}

/// Queues a line to `target` at `rate` mm/s.
pub(super) fn line(m: &mut Motion, target: &[f64], rate: f64, tag: MoveTag) -> bool {
    m.append_line(&LineRequest {
        target: target.to_vec(),
        rate_mm_s: rate,
        seek: false,
        no_segmentation: false,
        tag,
    })
    .expect("line accepted")
}

/// Advances in steps of `step_us` until idle (bounded), returning every output and the `until` of the call
/// that produced it.
pub(super) fn run_to_idle(m: &mut Motion, step_us: u64) -> Vec<(u64, MotionOutput)> {
    let mut outputs = Vec::new();
    let mut now = m.now_us();
    for _ in 0..1_000_000 {
        if m.is_idle() {
            break;
        }
        now += step_us;
        let mut out = Vec::new();
        m.advance(now, &mut out);
        outputs.extend(out.into_iter().map(|o| (now, o)));
    }
    assert!(m.is_idle(), "motion did not finish");
    outputs
}

/// Sum of piece deltas per actuator for `tag`.
pub(super) fn steps_of(outputs: &[(u64, MotionOutput)], tag: MoveTag) -> [i64; 6] {
    let mut sum = [0_i64; 6];
    for (_, o) in outputs {
        if let MotionOutput::Piece { piece, tag: t, .. } = o {
            if *t == tag {
                for (s, d) in sum.iter_mut().zip(piece.deltas) {
                    *s += i64::from(d);
                }
            }
        }
    }
    sum
}

/// Time of the first `BlockStarted` / last `BlockFinished` of `tag`.
pub(super) fn block_span(outputs: &[(u64, MotionOutput)], tag: MoveTag) -> (u64, u64) {
    let start = outputs
        .iter()
        .find_map(|(_, o)| match o {
            MotionOutput::BlockStarted { at_us, tag: t } if *t == tag => Some(*at_us),
            _ => None,
        })
        .expect("started");
    let end = outputs
        .iter()
        .rev()
        .find_map(|(_, o)| match o {
            MotionOutput::BlockFinished { at_us, tag: t } if *t == tag => Some(*at_us),
            _ => None,
        })
        .expect("finished");
    (start, end)
}

/// Asserts `a` and `b` agree within `tol`.
pub(super) fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tolerance {tol})");
}
