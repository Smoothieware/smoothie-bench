//! Kinematic tree tests (plan 03 step 3.5): gantry sweep, table-moving equivalence, revolute joints, structural
//! errors.
mod support;

use bench_config::definition::{
    Attachment, JointDefinition, JointKind, JointValueSource, LinkDefinition, Transform,
};
use bench_config::MachineDefinition;
use bench_machine::{build_tree, KinematicTree, TreeError};
use bench_types::{JointId, LinkId};
use glam::DVec3;
use support::template;

fn outputs() -> Vec<String> {
    vec!["x".into(), "y".into(), "z".into()]
}

fn link_mut<'a>(def: &'a mut MachineDefinition, id: &str) -> &'a mut LinkDefinition {
    def.tree.links.iter_mut().find(|l| l.link_id.as_str() == id).unwrap()
}

fn joint_mut<'a>(def: &'a mut MachineDefinition, id: &str) -> &'a mut JointDefinition {
    def.tree.joints.iter_mut().find(|j| j.joint_id.as_str() == id).unwrap()
}

/// Gantry variant of the mill: Y moves the gantry (x_gantry hangs from y_carriage), the workpiece sits on the
/// fixed frame.
fn gantry() -> MachineDefinition {
    let mut def = template("mill_3axis_300");
    let mount = link_mut(&mut def, "y_carriage").attachments.remove(0);
    link_mut(&mut def, "frame").attachments.push(mount);
    joint_mut(&mut def, "joint_x").parent_link = LinkId::new("y_carriage");
    def
}

/// Table-moving variant: the template (Y moves the table) with its Y joint reversed.
fn table_moving() -> MachineDefinition {
    let mut def = template("mill_3axis_300");
    joint_mut(&mut def, "joint_y").axis_in_parent = [0.0, -1.0, 0.0];
    def
}

fn tool_in_part(tree: &KinematicTree, axes: [f64; 3]) -> DVec3 {
    let mut joints = vec![0.0; tree.joints().len()];
    tree.joint_values(&axes, &axes, &axes, &mut joints);
    let mut pose = tree.new_pose();
    tree.evaluate(&joints, &mut pose);
    tree.tool_in_part(&pose).translation
}

#[test]
fn gantry_grid_sweep_puts_the_tool_where_the_axes_say() {
    let tree = build_tree(&gantry(), &outputs()).unwrap();
    let mut joints = vec![0.0; tree.joints().len()];
    let mut pose = tree.new_pose();
    for x in [0.0, 75.0, 150.0, 300.0] {
        for y in [0.0, 100.0, 300.0] {
            for z in [-100.0, -50.0, 0.0] {
                tree.joint_values(&[x, y, z], &[x, y, z], &[x, y, z], &mut joints);
                tree.evaluate(&joints, &mut pose);
                let tip = tree.tool_tip(&pose).translation;
                assert!(tip.abs_diff_eq(DVec3::new(x, y, z - 40.0), 1e-9), "{x} {y} {z}: {tip}");
                let in_part = tree.tool_in_part(&pose).translation;
                assert!(in_part.abs_diff_eq(DVec3::new(x, y, z + 60.0), 1e-9), "{in_part}");
                assert!(tree.tool_axis(&pose).abs_diff_eq(DVec3::new(0.0, 0.0, -1.0), 1e-12));
            }
        }
    }
}

#[test]
fn table_moving_variant_gives_the_same_tool_in_part() {
    let gantry = build_tree(&gantry(), &outputs()).unwrap();
    let table = build_tree(&table_moving(), &outputs()).unwrap();
    for axes in [[0.0, 0.0, 0.0], [12.5, 250.0, -33.0], [300.0, 7.0, -100.0]] {
        let a = tool_in_part(&gantry, axes);
        let b = tool_in_part(&table, axes);
        assert!(a.abs_diff_eq(b, 1e-9), "{axes:?}: gantry {a}, table {b}");
    }
}

#[test]
fn template_table_moves_so_part_y_is_negated() {
    let tree = build_tree(&template("mill_3axis_300"), &outputs()).unwrap();
    let p = tool_in_part(&tree, [10.0, 20.0, -5.0]);
    assert!(p.abs_diff_eq(DVec3::new(10.0, -20.0, 55.0), 1e-9), "{p}");
}

fn with_rotor() -> MachineDefinition {
    let mut def = template("mill_3axis_300");
    def.tree.joints.push(JointDefinition {
        joint_id: JointId::new("spin"),
        parent_link: LinkId::new("frame"),
        kind: JointKind::Revolute,
        axis_in_parent: [0.0, 0.0, 1.0],
        value_source: JointValueSource::Constant { value: 0.0 },
        limits: None,
        scale: 1.0,
        offset: 0.0,
    });
    def.tree.links.push(LinkDefinition {
        link_id: LinkId::new("rotor"),
        parent_joint: Some(JointId::new("spin")),
        origin: Transform::default(),
        visual: Vec::new(),
        collision: Vec::new(),
        attachments: vec![Attachment::Marker {
            name: "rim".into(),
            offset: Transform { translation: [1.0, 0.0, 0.0], ..Transform::default() },
        }],
    });
    def
}

#[test]
fn revolute_about_z() {
    let tree = build_tree(&with_rotor(), &outputs()).unwrap();
    let spin = usize::from(tree.joint_index("spin").unwrap().0);
    let rotor = tree.link_index("rotor").unwrap();
    let rim = tree.named("rim").unwrap();
    let mut joints = vec![0.0; tree.joints().len()];
    let mut pose = tree.new_pose();
    for (angle, expected) in [(0.0, DVec3::X), (90.0, DVec3::Y), (180.0, -DVec3::X)] {
        joints[spin] = angle;
        tree.evaluate(&joints, &mut pose);
        let p = pose.link(rotor).transform_point(DVec3::X);
        assert!(p.abs_diff_eq(expected, 1e-9), "{angle}: {p}");
        let marker = tree.frame(&pose, rim).translation;
        assert!(marker.abs_diff_eq(expected, 1e-9), "{angle}: {marker}");
    }
}

/// The rotor axis sits at (10, 5, 0) on a fixed hub, and the rotor link origin is 2 mm along its X: the
/// rotor's point (1, 0, 0) is at hub + R(θ)·(3, 0, 0).
#[test]
fn revolute_about_an_offset_axis() {
    let mut def = with_rotor();
    def.tree.joints.push(JointDefinition {
        joint_id: JointId::new("hub_joint"),
        parent_link: LinkId::new("frame"),
        kind: JointKind::Fixed,
        axis_in_parent: [0.0, 0.0, 1.0],
        value_source: JointValueSource::Constant { value: 0.0 },
        limits: None,
        scale: 1.0,
        offset: 0.0,
    });
    def.tree.links.push(LinkDefinition {
        link_id: LinkId::new("hub"),
        parent_joint: Some(JointId::new("hub_joint")),
        origin: Transform { translation: [10.0, 5.0, 0.0], ..Transform::default() },
        visual: Vec::new(),
        collision: Vec::new(),
        attachments: Vec::new(),
    });
    joint_mut(&mut def, "spin").parent_link = LinkId::new("hub");
    link_mut(&mut def, "rotor").origin.translation = [2.0, 0.0, 0.0];
    let tree = build_tree(&def, &outputs()).unwrap();
    let spin = usize::from(tree.joint_index("spin").unwrap().0);
    let rotor = tree.link_index("rotor").unwrap();
    let mut joints = vec![0.0; tree.joints().len()];
    let mut pose = tree.new_pose();
    let hub = DVec3::new(10.0, 5.0, 0.0);
    for (angle, expected) in [
        (0.0, DVec3::new(3.0, 0.0, 0.0)),
        (90.0, DVec3::new(0.0, 3.0, 0.0)),
        (180.0, DVec3::new(-3.0, 0.0, 0.0)),
    ] {
        joints[spin] = angle;
        tree.evaluate(&joints, &mut pose);
        let p = pose.link(rotor).transform_point(DVec3::X);
        assert!(p.abs_diff_eq(hub + expected, 1e-9), "{angle}: {p}");
    }
}

#[test]
fn cycle_is_rejected() {
    let mut def = template("mill_3axis_300");
    joint_mut(&mut def, "joint_x").parent_link = LinkId::new("z_slide");
    assert!(
        matches!(build_tree(&def, &outputs()), Err(TreeError::Cycle(_))),
        "{:?}",
        build_tree(&def, &outputs()).err()
    );
}

#[test]
fn multiple_roots_are_rejected() {
    let mut def = template("mill_3axis_300");
    link_mut(&mut def, "x_gantry").parent_joint = None;
    def.tree.joints.retain(|j| j.joint_id.as_str() != "joint_x");
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::MultipleRoots(id)) if id == "x_gantry"));
}

#[test]
fn orphan_link_is_rejected() {
    let mut def = template("mill_3axis_300");
    def.tree.links.push(LinkDefinition {
        link_id: LinkId::new("loose"),
        parent_joint: None,
        origin: Transform::default(),
        visual: Vec::new(),
        collision: Vec::new(),
        attachments: Vec::new(),
    });
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::OrphanLink(id)) if id == "loose"));
}

#[test]
fn unknown_references_are_rejected() {
    let mut def = template("mill_3axis_300");
    link_mut(&mut def, "z_slide").parent_joint = Some(JointId::new("nope"));
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::UnknownJoint { .. })));
    let mut def = template("mill_3axis_300");
    joint_mut(&mut def, "joint_z").parent_link = LinkId::new("nowhere");
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::UnknownLink { .. })));
    let mut def = template("mill_3axis_300");
    def.tree.root = LinkId::new("ghost");
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::UnknownRoot(_))));
    let mut def = template("mill_3axis_300");
    joint_mut(&mut def, "joint_z").value_source = JointValueSource::SolverOutput { joint: JointId::new("w") };
    assert!(matches!(build_tree(&def, &outputs()), Err(TreeError::UnknownSolverOutput { .. })));
}

#[test]
fn makera_part_turns_about_the_chuck_while_the_table_stays_fixed() {
    let tree = build_tree(&template("makera_carvera"), &outputs()).unwrap();
    let mut joints = vec![0.0; tree.joints().len()];
    let mut pose = tree.new_pose();
    for (angle, offset) in [(0.0, DVec3::Z * 10.0), (90.0, DVec3::new(0.0, 25.0, 35.0))] {
        let axes = [0.0, 0.0, 0.0, angle];
        tree.joint_values(&axes, &axes, &axes, &mut joints);
        tree.evaluate(&joints, &mut pose);
        let table = pose.link(tree.link_index("table").unwrap()).translation;
        let part = tree.frame(&pose, tree.named("part_frame").unwrap()).translation;
        assert!(table.abs_diff_eq(DVec3::new(-185.5, -125.0, -145.0), 1e-9));
        assert!(part.abs_diff_eq(table + offset, 1e-9), "{angle}: {part}");
    }
}
