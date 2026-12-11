//! Table-table five-axis mill: the Y table carries an A cradle that carries a C rotary table.
use super::router::{self, box_visual};
use super::router_parts::fixed_joint;
use bench_config::definition::{
    ActuatorBinding, ActuatorRole, ActuatorUnit, AxisDefinition, AxisKind, FiveAxisArrangement,
    FiveAxisKinematics, HomeDirection, JointDefinition, JointKind, JointValueSource, KinematicsDefinition,
    Attachment, Shape, Transform, VisualDefinition, WorkholdingKind,
};
use bench_config::MachineDefinition;
use bench_types::{ActuatorId, AxisId, JointId, LinkId};

pub(super) const TRUNNION: &str = "five_axis_trunnion";
/// Steps per degree: 200-step motor, 16 microsteps and a 10:1 harmonic reduction, rounded as the template does.
const STEPS_PER_DEGREE: f64 = 88.888_889;
/// Height of the C table surface above the A rotation axis.
const PIVOT_HEIGHT: f64 = 30.0;
const CRADLE: [f32; 4] = [0.35, 0.37, 0.42, 1.0];
const ROTARY: [f32; 4] = [0.55, 0.57, 0.60, 1.0];

fn axis(letter: char, limit: f64) -> AxisDefinition {
    AxisDefinition {
        axis_id: AxisId(letter),
        kind: AxisKind::Rotary,
        min: -limit,
        max: limit,
        home_position: 0.0,
        home_direction: HomeDirection::Min,
        max_speed: 60.0,
        max_acceleration: 300.0,
        rotary_wraps: false,
    }
}

fn actuator(index: u8, role: ActuatorRole) -> ActuatorBinding {
    ActuatorBinding {
        board: None,
        actuator: ActuatorId(index),
        role,
        steps_per_unit: Some(if index == 4 { 80.0 } else { STEPS_PER_DEGREE }),
        direction_sign: 1,
        unit: ActuatorUnit::Degree,
        gear_ratio: 1.0,
    }
}

/// Replaces the fixed table by the A cradle and C table. SmoothieV2 letters the actuators 3 to 5 as A, B, C, so
/// actuator 4 stays a spare and C is actuator 5.
pub(super) fn install(definition: &mut MachineDefinition) {
    let (a, c) = (AxisId('a'), AxisId('c'));
    definition.axes.extend([axis('a', 110.0), axis('c', 360.0)]);
    definition.actuators.extend([
        actuator(3, ActuatorRole::Motion { axis: a }),
        actuator(4, ActuatorRole::Auxiliary { name: "spare_b".into() }),
        actuator(5, ActuatorRole::Motion { axis: c }),
    ]);
    definition.power_on.actuator_positions.extend([(ActuatorId(3), 0.0), (ActuatorId(4), 0.0), (ActuatorId(5), 0.0)]);
    definition.kinematics = KinematicsDefinition::FiveAxis(FiveAxisKinematics {
        arrangement: FiveAxisArrangement::TableTable { tilt_axis: a, rotate_axis: c },
        pivot_offset: [0.0; 3],
    });
    let datum = definition.workholding.first().map_or(0.0, |row| row.mount_offset.translation[2]);
    let tree = &mut definition.tree;
    let Some(table) = tree.links.iter_mut().find(|link| link.link_id.as_str() == "table") else { return };
    let centre = table.visual.first().map_or([0.0; 2], |deck| [deck.offset.translation[0], deck.offset.translation[1]]);
    table.attachments.retain(|attachment| !matches!(attachment, Attachment::WorkpieceMount { .. }));
    let radius = 60.0;
    let pivot = fixed_joint(tree, "table", "a_pivot");
    let mut pivot_link = router::link("a_pivot", Some(pivot), Vec::new());
    pivot_link.origin = Transform { translation: [centre[0], centre[1], datum - PIVOT_HEIGHT], ..Transform::default() };
    tree.links.push(pivot_link);
    let joint = |id: &str, parent: &str, direction: [f64; 3], source: AxisId, limit: f64| JointDefinition {
        joint_id: JointId::new(id),
        parent_link: LinkId::new(parent),
        kind: JointKind::Revolute,
        axis_in_parent: direction,
        value_source: JointValueSource::Axis { axis: source },
        limits: Some((-limit, limit)),
        scale: 1.0,
        offset: 0.0,
    };
    tree.joints.push(joint("joint_a", "a_pivot", [1.0, 0.0, 0.0], a, 110.0));
    tree.joints.push(joint("joint_c", "a_cradle", [0.0, 0.0, 1.0], c, 360.0));
    tree.links.push(router::link(
        "a_cradle",
        Some(JointId::new("joint_a")),
        vec![box_visual([2.0 * radius + 40.0, 70.0, 14.0], [0.0, 0.0, 12.0], CRADLE)],
    ));
    let top = VisualDefinition {
        shape: Shape::Cylinder { radius, height: 12.0 },
        offset: Transform { translation: [0.0, 0.0, PIVOT_HEIGHT - 6.0], ..Transform::default() },
        color: ROTARY,
        material_name: None,
    };
    let mut c_table = router::link("c_table", Some(JointId::new("joint_c")), vec![top.clone()]);
    let mount = Transform { translation: [0.0, 0.0, PIVOT_HEIGHT], ..Transform::default() };
    c_table.attachments.push(Attachment::WorkpieceMount { mount_id: "table_mount".into(), offset: mount });
    c_table.collision.push(router::collision(&top));
    tree.links.push(c_table);
    if let Some(holding) = definition.workholding.first_mut() {
        holding.kind = WorkholdingKind::TiltTable;
        holding.attached_to = LinkId::new("c_table");
        holding.footprint = top.shape;
        holding.mount_offset = mount;
    }
}
