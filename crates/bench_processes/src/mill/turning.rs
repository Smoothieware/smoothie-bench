//! Turning in chuck coordinates. Ordinary cuts use the envelope over a revolution.
//! For threading the edge follows the measured spindle phase instead.
use super::{EditOp, EditToken, MillProcess, PendingEdit, Pose, ProcessOutput, StampBody, StampSweep,
    SweepPath, ToolDefinition, ToolMotionSegment, WorkpieceQuery, warnings};
use glam::DVec3;
use std::f64::consts::TAU;

impl MillProcess {
    pub(super) fn turn(&mut self, process: usize, s: &ToolMotionSegment, tool: &ToolDefinition,
        work: &dyn WorkpieceQuery, out: &mut ProcessOutput) {
        let Some((lo, hi)) = work.bounds() else { return };
        let a = s.from.translation;
        let b = s.to.translation;
        let (p, q) = if a.z <= b.z { (a, b) } else { (b, a) };
        let axis = -self.origin;
        let radius = |v: DVec3| (v - axis).truncate().length();
        let outer = (hi - lo).truncate().length() * 0.5 + 0.1;
        let width = tool.diameter_mm;
        let id = tool.id.as_str();
        let nearest = radius(p).min(radius(q));
        let obstacle = self.params.fixtures.iter().find(|f| f.id.starts_with("lathe:")
            && p.z - width / 2.0 <= f.max.z && q.z + width / 2.0 >= f.min.z
            && nearest <= f.max.x - axis.x);
        let collision = obstacle.is_some() || (p.z + self.origin.z - width / 2.0 < 14.0 && nearest < 65.0);
        let body = obstacle.map_or_else(|| "chuck jaws".to_owned(), |f|
            f.id.trim_start_matches("lathe:").trim_start_matches("rotary_holding_")
                .trim_start_matches("lathe_tooling_").replace('_', " "));
        if self.latch(warnings::MILL_TABLE_COLLISION, collision,
            || format!("The lathe tool reached the {body}."), out) {
            Self::collision(s, &Pose::new(b, DVec3::Z), (id, "insert", &body), None, out);
            out.pause |= self.params.pause_on_crash;
        }
        if collision || p.z - width > hi.z || q.z + width < lo.z || radius(p).min(radius(q)) >= outer {
            return;
        }
        let internal = matches!(id, "turn_bore" | "turn_centre");
        let (mut r0, mut r1) = (radius(p), radius(q));
        if q.z - p.z < 1e-6 {
            r0 = if internal { r0.max(r1) } else { r0.min(r1) };
            r1 = r0;
        }
        // A chord through a revolution gouges the core. Subdivide by the
        // sagitta at the tip, even when the axis hardly moves.
        if matches!(id, "turn_thread" | "turn_knurl") {
            let angle = TAU * (s.spindle_turns[1] - s.spindle_turns[0]).abs();
            let limit = (2.0 * work.pitch_mm() / r0.max(r1).max(0.01)).sqrt().min(0.25);
            if angle > limit && s.t1.0 > s.t0.0 + 1 {
                let mut left = s.clone();
                let mut right = s.clone();
                let mid = a.lerp(b, 0.5);
                left.to.translation = mid;
                right.from.translation = mid;
                left.t1.0 = s.t0.0.midpoint(s.t1.0);
                right.t0 = left.t1;
                left.spindle_turns[1] = s.spindle_turns[0].midpoint(s.spindle_turns[1]);
                right.spindle_turns[0] = left.spindle_turns[1];
                self.turn(process, &left, tool, work, out);
                self.turn(process, &right, tool, work, out);
                return;
            }
        }
        let mut start = Pose::new(DVec3::new(axis.x, axis.y, p.z - width * 0.5), DVec3::Z);
        let mut end = start;
        let mut length = q.z - p.z + width;
        let body = match id {
            "turn_thread" | "turn_knurl" => {
                let edge = |v: DVec3, turns: f64| {
                    let (sin, cos) = (std::f64::consts::FRAC_PI_2 - TAU * turns).sin_cos();
                    let radial = DVec3::new(cos, sin, 0.0);
                    let tip = DVec3::new(axis.x, axis.y, v.z) + radial * radius(v);
                    Pose::new(tip, radial)
                };
                start = edge(a, s.spindle_turns[0]);
                end = edge(b, s.spindle_turns[1]);
                StampBody::revolved(bench_workpiece::tool_profile::ToolProfile::flat(
                    width.min(0.6), 4.0, width.min(0.6), 4.0))
            }
            "turn_centre" | "turn_bore" => {
                let r = if id == "turn_centre" { width / 2.0 } else { r0.max(r1) };
                if r <= 0.0 { return; }
                start.position.z = p.z;
                end = start;
                length = (hi.z - p.z).max(0.001);
                StampBody::Annulus { inner: [0.0; 2], outer: r, length }
            }
            _ => {
                // The leading edge sweeps the taper. Stretching each short segment
                // over the entire blade width produces a staircase at every joint.
                if (r1 - r0).abs() > 1e-8 && q.z - p.z > 1e-6 {
                    start.position.z = p.z + if r1 > r0 { width * 0.5 } else { -width * 0.5 };
                    end = start;
                    length = q.z - p.z;
                }
                StampBody::Annulus {
                    inner: [r0.min(outer - 0.001), r1.min(outer - 0.001)], outer, length,
                }
            }
        };
        let sweep = StampSweep {
            body, path: SweepPath { start, end, max_substep_mm: work.pitch_mm() * 0.5 }, tag: self.params.tag,
        };
        let off = s.spindle_target_rpm <= 0.0;
        let slow = !off && s.spindle_rpm < 0.9 * s.spindle_target_rpm;
        let hit = (off || slow) && work.sweep_overlaps(&sweep, true);
        self.latch(warnings::MILL_CUT_WITHOUT_SPINDLE, off && hit, || "The chuck is stopped.".to_owned(), out);
        self.latch(warnings::MILL_SPINDLE_NOT_AT_SPEED, slow && hit, || "The chuck is still accelerating.".to_owned(), out);
        if off || slow { return; }
        self.stats.edits += 1;
        let token = EditToken { process, segment_id: s.id, assembly_id: s.assembly_id.clone(), tool: Some(tool.id.clone()), t0: s.t0, t1: s.t1,
            path_mm: a.distance(b), rpm: f64::from(s.spindle_rpm), tip_part_mm: Some(b.to_array()) };
        out.edits.push(PendingEdit { token, op: EditOp::Subtract { sweep } });
    }
}
