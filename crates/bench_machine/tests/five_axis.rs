//! Plan 03 step 3.17: tool pose in the part frame of the two five-axis templates against analytic values.
mod support;

use bench_machine::solver::build_solver;
use bench_machine::{build_tree, KinematicTree};
use bench_types::Isometry3;
use glam::{DQuat, DVec3};
use support::template;

/// Tool tip pose in the part frame and the tool direction there, for logical `axes` (x, y, z, then the rotaries).
fn pose(id: &str, axes: &[f64]) -> (Isometry3, DVec3, Isometry3) {
    let def = template(id);
    let solver = build_solver(&def).expect("solver");
    let names = solver.describe().layout.outputs;
    let tree: KinematicTree = build_tree(&def, &names).expect("tree");
    let ordered: Vec<f64> = def
        .axes
        .iter()
        .map(|a| axes["xyzabc".find(a.axis_id.0.to_string().as_str()).expect("axis letter")])
        .collect();
    let outputs: Vec<f64> = names.iter().map(|n| axes["xyzabc".find(n.as_str()).expect("output")]).collect();
    let mut joints = vec![0.0; tree.joints().len()];
    let mut out = tree.new_pose();
    tree.joint_values(&ordered, &outputs, &ordered, &mut joints);
    tree.evaluate(&joints, &mut out);
    let part = tree.tool_in_part(&out);
    let axis = tree.named_frame(tree.named("tool_tip").expect("tool_tip")).axis;
    (part, part.transform_vector(axis), tree.tool_tip(&out))
}

fn near(a: DVec3, b: DVec3, what: &str) {
    assert!((a - b).length() < 1e-9, "{what}: {a} vs {b}");
}

/// `part = (P · Rx(a) · Rz(c) · M)^-1 · tool`: only the table turns, `M` is the workpiece mount under the C table.
#[test]
fn trunnion_tool_in_part_matches_the_analytic_chain() {
    let mount = DVec3::new(0.0, 0.0, -20.0);
    for xyz in [[0.0, 0.0, -50.0], [12.0, -7.0, -63.0]] {
        let base = [xyz[0], xyz[1], xyz[2], 0.0, 0.0, 0.0];
        let (flat, flat_axis, tool) = pose("mill_5axis_trunnion", &base);
        near(flat_axis, DVec3::NEG_Z, "flat tool axis");
        // With A = C = 0 the part frame is the pivot moved by the mount offset.
        let pivot = tool.translation - flat.translation - mount;
        for (a, c) in [(0.0, 0.0), (45.0, 0.0), (0.0, 90.0), (45.0, 90.0), (-30.0, 215.0)] {
            let mut axes = base;
            (axes[3], axes[5]) = (a, c);
            let (part, axis, turned_tool) = pose("mill_5axis_trunnion", &axes);
            near(turned_tool.translation, tool.translation, "the table does not move the tool");
            let r = DQuat::from_rotation_x(f64::to_radians(a)) * DQuat::from_rotation_z(f64::to_radians(c));
            let expected = r.inverse() * (tool.translation - pivot) - mount;
            near(part.translation, expected, &format!("A{a} C{c} position"));
            near(axis, r.inverse() * DVec3::NEG_Z, &format!("A{a} C{c} axis"));
        }
    }
}

/// Head-head: B then A turn the head, so the tool direction is `Ry(b) · Rx(a) · -Z` and the tip swings on the
/// 40 mm from the pivot to the tool mount (plus the tool itself).
#[test]
fn head_tool_axis_and_tip_follow_b_then_a() {
    let (flat, _, _) = pose("mill_5axis_head", &[0.0, 0.0, -50.0, 0.0, 0.0, 0.0]);
    let (up, _, _) = pose("mill_5axis_head", &[0.0, 0.0, -50.0, 90.0, 0.0, 0.0]);
    // A 90 degrees turns the arm from -Z to +Y: the tip moves by (0, L, L).
    let arm = up.translation.y - flat.translation.y;
    assert!(arm >= 40.0 - 1e-9, "arm {arm}");
    let pivot = flat.translation + DVec3::new(0.0, 0.0, arm);
    for (a, b) in [(0.0, 0.0), (45.0, 0.0), (0.0, 45.0), (30.0, -60.0), (-90.0, 90.0)] {
        let (part, axis, _) = pose("mill_5axis_head", &[0.0, 0.0, -50.0, a, b, 0.0]);
        let r = DQuat::from_rotation_y(f64::to_radians(b)) * DQuat::from_rotation_x(f64::to_radians(a));
        near(axis, r * DVec3::NEG_Z, &format!("A{a} B{b} axis"));
        near(part.translation, pivot + r * DVec3::new(0.0, 0.0, -arm), &format!("A{a} B{b} tip"));
    }
}
