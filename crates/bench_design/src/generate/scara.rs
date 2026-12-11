//! Morgan SCARA: two coupled arm angles and a Z stage under the pinned `morgan` arm solution.
//!
//! The tree follows the solver's Cartesian output (as the shipped pick-and-place template does), so the head
//! lands where the firmware puts it. The arms themselves are not drawn: only the base pedestal is.
use super::{advice, number, router, router_parts::fixed_joint};
use crate::CatalogueValue;
use bench_config::definition::{
    ActuatorRole, ActuatorUnit, JointDefinition, JointKind, JointValueSource, KinematicsDefinition,
    ScaraKinematics, Shape, VisualDefinition,
};
use bench_config::MachineDefinition;
use bench_types::JointId;
use std::collections::BTreeMap;

pub(super) const MORGAN: &str = "morgan_scara";
/// Elbow cosine the pinned firmware refuses beyond (`morgan_undefined_min` and `_max`).
const UNDEFINED: f64 = 0.95;
/// Steps per degree: 200-step motor, 16 microsteps, 9:1 reduction, one arm turn is 360 degrees.
const STEPS_PER_DEGREE: f64 = 80.0;
const PEDESTAL: [f32; 4] = [0.20, 0.30, 0.40, 1.0];

/// Placement of the arm base that keeps the whole work rectangle inside the arms' reach.
pub(super) struct Geometry {
    pub arm1: f64,
    pub arm2: f64,
    pub offset: [f64; 2],
}

impl Geometry {
    /// The base sits centred behind the front edge; `Err` says why the arms cannot cover the rectangle.
    pub(super) fn read(settings: &BTreeMap<String, CatalogueValue>, travel: [f64; 2]) -> Result<Self, String> {
        let (Some(arm1), Some(arm2)) = (number(settings, "arm_1_mm"), number(settings, "arm_2_mm")) else {
            return Err("The SCARA architecture needs both arm lengths.".into());
        };
        let reach = |cos: f64| (arm1 * arm1 + arm2 * arm2 + 2.0 * arm1 * arm2 * cos).sqrt();
        let (near, far) = (reach(-UNDEFINED), reach(UNDEFINED));
        let base_y = -(near * 1.1).ceil();
        let offset = [travel[0] / 2.0, base_y];
        let corner = ((travel[0] / 2.0).powi(2) + (travel[1] - base_y).powi(2)).sqrt();
        if corner > far {
            return Err(format!(
                "The arms ({arm1} and {arm2} mm) reach {far:.0} mm; the work rectangle needs {corner:.0} mm."
            ));
        }
        Ok(Self { arm1, arm2, offset })
    }

    pub(super) fn install(&self, definition: &mut MachineDefinition, travel: [f64; 3]) {
        definition.kinematics = KinematicsDefinition::Scara(ScaraKinematics {
            arm1_length: self.arm1,
            arm2_length: self.arm2,
            offset: self.offset,
            ..ScaraKinematics::default()
        });
        for (axis, span) in definition.axes.iter_mut().zip(travel) {
            axis.min = 0.0;
            axis.max = span;
            axis.home_position = 0.0;
        }
        for (index, binding) in definition.actuators.iter_mut().take(3).enumerate() {
            binding.role = ActuatorRole::Coupled { solver_input: index as u8 };
            if index < 2 {
                binding.unit = ActuatorUnit::Degree;
                binding.steps_per_unit = Some(STEPS_PER_DEGREE);
            }
        }
        definition.power_on.actuator_positions.clear();
        self.install_tree(definition);
    }

    fn install_tree(&self, definition: &mut MachineDefinition) {
        let ranges: Vec<(f64, f64)> = definition.axes.iter().map(|axis| (axis.min, axis.max)).collect();
        let table_top = definition.workholding.first().map_or(0.0, |row| row.mount_offset.translation[2]);
        let tree = &mut definition.tree;
        tree.links.retain(|link| matches!(link.link_id.as_str(), "frame" | "table" | "head"));
        tree.joints.clear();
        for link in &mut tree.links {
            if link.link_id.as_str() == "frame" {
                link.visual = vec![VisualDefinition {
                    shape: Shape::Cylinder { radius: 45.0, height: 120.0 },
                    offset: bench_config::definition::Transform {
                        translation: [self.offset[0], self.offset[1], table_top + 60.0],
                        ..bench_config::definition::Transform::default()
                    },
                    color: PEDESTAL,
                    material_name: None,
                }];
            }
        }
        let table = fixed_joint(tree, "frame", "table");
        let mut parent = "frame".to_owned();
        let mut chain = Vec::new();
        for (index, (name, direction)) in
            [("x", [1.0, 0.0, 0.0]), ("y", [0.0, 1.0, 0.0]), ("z", [0.0, 0.0, 1.0])].into_iter().enumerate()
        {
            let child = if name == "z" { "head".to_owned() } else { format!("{name}_motion") };
            let joint = JointId::new(format!("joint_{name}"));
            tree.joints.push(JointDefinition {
                joint_id: joint.clone(),
                parent_link: bench_types::LinkId::new(parent.clone()),
                kind: JointKind::Prismatic,
                axis_in_parent: direction,
                value_source: JointValueSource::SolverOutput { joint: JointId::new(name) },
                limits: Some(ranges[index]),
                scale: 1.0,
                offset: 0.0,
            });
            chain.push((child.clone(), joint));
            parent = child;
        }
        for link in &mut tree.links {
            if link.link_id.as_str() == "table" {
                link.parent_joint = Some(table.clone());
            }
            if link.link_id.as_str() == "head" {
                link.parent_joint = chain.last().map(|(_, joint)| joint.clone());
            }
        }
        for (child, joint) in chain.into_iter().take(2) {
            tree.links.push(router::link(&child, Some(joint), Vec::new()));
        }
    }
}

/// The non-blocking note that explains what the SCARA tree does and does not show.
pub(super) fn assumptions(design: &bench_config::definition::design::MachineDesign) -> advice::DesignFinding {
    advice::warning(
        design,
        ("WIZ_SCARA_ASSUMPTIONS", "architecture"),
        "scara",
        "The SCARA arms are not drawn; the head follows the firmware's Cartesian output.".into(),
        &serde_json::json!(STEPS_PER_DEGREE),
        vec![
            "Arm motors use 80 steps per degree: 200 steps, 16 microsteps and a 9:1 reduction.".into(),
            "No endstops are written: homing a Morgan arm needs angle switches that this step does not place.".into(),
        ],
        None,
    )
}
