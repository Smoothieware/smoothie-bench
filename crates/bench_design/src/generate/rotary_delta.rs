//! Guided moving-tool rotary delta using the pinned firmware's angular actuators.
use super::{
    advice, axes::RouterAxis, number, physics::estimate, router, DesignChart, DesignEvaluation, DesignRequest,
};
use crate::{CatalogueFrameClass, CatalogueValue};
use bench_config::definition::design::{EndstopChoice, PlateShape};
use bench_config::definition::{
    ActuatorRole, ActuatorUnit, Attachment, EndstopBasis, HomeDirection, JointDefinition, JointKind,
    JointValueSource, KinematicsDefinition, RotaryDeltaKinematics, Transform, ROTARY_DELTA_HOME_OVERRUN_MM,
};
use bench_config::MachineDefinition;
use bench_types::{JointId, LinkId};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

pub(super) const MOVING_TOOL: &str = "rotary_delta_tool_moving";
const SOURCE: &str = "Pinned SmoothieV2 RotaryDeltaSolution and Endstops (rotary delta homing).";
const FRAME: [f32; 4] = [0.20, 0.30, 0.40, 1.0];
const ARM: [f32; 4] = [0.51, 0.57, 0.61, 1.0];

pub(super) struct Geometry {
    kinematics: RotaryDeltaKinematics,
    spans: [f64; 3],
    home_angle: f64,
    home_z: f64,
    steps_per_degree: f64,
}

impl Geometry {
    pub(super) fn read(
        request: &DesignRequest,
        settings: &BTreeMap<String, CatalogueValue>,
    ) -> Result<Self, &'static str> {
        let PlateShape::DeltaTriangle { side } = request.design.heads[0].plate.shape else {
            return Err("Select a triangular effector in Head layout for the rotary delta.");
        };
        if !request.design.axes.is_empty() {
            return Err("Use the common angular calibration in Travel for the three rotary arms.");
        }
        let value = |key| number(settings, key).ok_or("The rotary delta catalogue is missing a dimension.");
        let kinematics = RotaryDeltaKinematics {
            delta_e: side,
            delta_f: value("base_side_mm")?,
            delta_re: value("forearm_mm")?,
            delta_rf: value("upper_arm_mm")?,
            // Physical tool and effector offsets are installed after the cutter is selected.
            delta_z_offset: value("base_wrist_z0_mm")?,
            delta_ee_offs: 0.0,
            tool_offset: 0.0,
            min_angle_deg: value("min_angle_deg")?,
            max_angle_deg: value("max_angle_deg")?,
            ..RotaryDeltaKinematics::default()
        };
        let home_angle = value("home_angle_deg")?;
        if kinematics.delta_re <= kinematics.delta_rf
            || !(kinematics.min_angle_deg < home_angle && home_angle < kinematics.max_angle_deg)
        {
            return Err("The forearm must exceed the upper arm length, and the switch angle must lie inside the actuator limits.");
        }
        let Some([_, _, home_z]) = kinematics.effector_position([home_angle; 3]) else {
            return Err("The switch angle does not produce a reachable centred home.");
        };
        let spans = [value("travel_x_mm")?, value("travel_y_mm")?, value("travel_z_mm")?];
        let steps_per_degree = value("steps_per_degree")?;
        let geometry = Self { kinematics, spans, home_angle, home_z, steps_per_degree };
        let search = geometry.kinematics.arm_angles([0.0, 0.0, home_z + ROTARY_DELTA_HOME_OVERRUN_MM]);
        if !geometry.reachable([0.0; 3])
            || home_z <= spans[2]
            || !search.is_some_and(|angles| {
                angles.iter().all(|angle| *angle > geometry.kinematics.min_angle_deg && *angle < home_angle)
            })
        {
            return Err("The centred origin, requested Z span and switch overrun must fit below the base with room for all three arms to home.");
        }
        Ok(geometry)
    }

    pub(super) fn prepare_axes(&self, axes: &mut [RouterAxis; 3]) {
        for (index, axis) in axes.iter_mut().enumerate() {
            axis.travel_mm = self.spans[index];
            axis.axis.min = if index == 2 { 0.0 } else { -self.spans[index] * 0.5 };
            axis.axis.max = if index == 2 { self.home_z } else { self.spans[index] * 0.5 };
            axis.axis.home_direction = HomeDirection::Max;
            axis.axis.home_position = if index == 2 { self.home_z } else { 0.0 };
            axis.endstop_min = EndstopChoice::Mechanical;
            axis.endstop_max = EndstopChoice::None;
            axis.actuator.role = ActuatorRole::Coupled { solver_input: index as u8 };
            axis.actuator.unit = ActuatorUnit::Degree;
            axis.actuator.steps_per_unit = Some(self.steps_per_degree);
        }
    }

    pub(super) fn install(
        &self,
        request: &DesignRequest,
        definition: &mut MachineDefinition,
        frame: &CatalogueFrameClass,
        result: &mut DesignEvaluation,
    ) {
        let head = &request.design.heads[0];
        let mount = &mut definition.workholding[0];
        let tool_at_origin_z = mount.mount_offset.translation[2] + self.spans[2];
        let plate_z = definition
            .tree
            .links
            .iter()
            .find(|row| row.link_id.as_str() == "head")
            .and_then(|row| row.visual.first())
            .map_or(0.0, |row| row.offset.translation[2]);
        let mut geometry = self.kinematics.clone();
        geometry.delta_ee_offs = head.plate.thickness_mm * 0.5;
        geometry.tool_offset = plate_z - tool_at_origin_z - geometry.delta_ee_offs;
        geometry.delta_z_offset += geometry.tool_offset + geometry.delta_ee_offs;
        definition.kinematics = KinematicsDefinition::RotaryDelta(geometry.clone());
        if let Some(angles) = geometry.arm_angles([0.0; 3]) {
            for (position, angle) in definition.power_on.actuator_positions.iter_mut().zip(angles) {
                position.1 = angle;
            }
        }
        for stop in &mut definition.endstops {
            if let Some(slot) = "xyz".find(stop.axis.0) {
                stop.position_basis = EndstopBasis::Actuator;
                stop.actuator = Some(definition.actuators[slot].actuator);
                stop.trigger_position = self.home_angle;
            }
        }
        mount.mount_offset = Transform::default();
        let bed = router::box_visual(
            [self.spans[0], self.spans[1], frame.plate_thickness_mm],
            [0.0, 0.0, -frame.plate_thickness_mm * 0.5],
            FRAME,
        );
        mount.footprint = bed.shape.clone();
        let tree = &mut definition.tree;
        tree.links.retain(|link| matches!(link.link_id.as_str(), "frame" | "table" | "head"));
        tree.joints.clear();
        let table_joint = router::fixed_joint(tree, "frame", "table");
        let mut tool_xy = [0.0; 2];
        for link in &mut tree.links {
            match link.link_id.as_str() {
                "frame" => link.visual.clear(),
                "table" => {
                    link.parent_joint = Some(table_joint.clone());
                    link.visual = vec![bed.clone()];
                    link.collision = vec![router::collision(&bed)];
                    for attachment in &mut link.attachments {
                        if let Attachment::WorkpieceMount { offset, .. } = attachment {
                            *offset = mount.mount_offset;
                        }
                    }
                }
                "head" => {
                    link.origin = super::linear_delta::head_alignment(link);
                    link.origin.translation[2] = -tool_at_origin_z;
                    link.parent_joint = Some(JointId::new("joint_z"));
                    if let Some(Attachment::ToolMount { offset, .. }) = link.attachments.first() {
                        tool_xy = [
                            link.origin.translation[0] - offset.translation[0],
                            link.origin.translation[1] - offset.translation[1],
                        ];
                    }
                }
                _ => {}
            }
        }
        for (index, (id, parent, child)) in
            [("x", "frame", "x_motion"), ("y", "x_motion", "y_motion"), ("z", "y_motion", "head")]
                .into_iter()
                .enumerate()
        {
            let joint = JointId::new(format!("joint_{id}"));
            let axis = &definition.axes[index];
            tree.joints.push(JointDefinition {
                joint_id: joint.clone(),
                parent_link: LinkId::new(parent),
                kind: JointKind::Prismatic,
                axis_in_parent: std::array::from_fn(|component| if component == index { 1.0 } else { 0.0 }),
                value_source: JointValueSource::SolverOutput { joint: JointId::new(id) },
                limits: Some((axis.min, axis.max)),
                scale: 1.0,
                offset: 0.0,
            });
            if child != "head" {
                tree.links.push(router::link(child, Some(joint), Vec::new()));
            }
        }
        let base_radius = crate::layout::delta_inradius(geometry.delta_f);
        let frame_size = frame.section_mm[0];
        let mut supports = Vec::new();
        for (arm, azimuth) in (0u8..3).zip([90.0_f64, 210.0, 330.0]) {
            let (sine, cosine) = azimuth.to_radians().sin_cos();
            let shoulder_id = format!("shoulder_{}", arm + 1);
            let shoulder_joint = router::fixed_joint(tree, "frame", &shoulder_id);
            let mut shoulder = router::link(&shoulder_id, Some(shoulder_joint), Vec::new());
            shoulder.origin = Transform {
                translation: [base_radius * cosine, base_radius * sine, geometry.delta_z_offset],
                rotation_euler_deg: [0.0, 0.0, azimuth],
            };
            tree.links.push(shoulder);
            let joint = JointId::new(format!("upper_arm_{}", arm + 1));
            tree.joints.push(JointDefinition {
                joint_id: joint.clone(),
                parent_link: LinkId::new(shoulder_id),
                kind: JointKind::Revolute,
                axis_in_parent: [0.0, 1.0, 0.0],
                value_source: JointValueSource::RotaryDeltaArm { arm },
                limits: Some((geometry.min_angle_deg, geometry.max_angle_deg)),
                scale: 1.0,
                offset: 0.0,
            });
            let support_radius = base_radius - frame_size / 2.0;
            supports.push(router::box_visual(
                [frame_size, frame_size, frame_size],
                [support_radius * cosine, support_radius * sine, geometry.delta_z_offset],
                FRAME,
            ));
            let arm_link = router::link(
                joint.as_str(),
                Some(joint.clone()),
                vec![router::box_visual(
                    [geometry.delta_rf, 10.0, 8.0],
                    [geometry.delta_rf / 2.0, 0.0, 0.0],
                    ARM,
                )],
            );
            tree.links.push(arm_link);
        }
        if let Some(frame) = tree.links.iter_mut().find(|row| row.link_id.as_str() == "frame") {
            frame.visual = supports;
        }
        self.evaluate_workspace(request, tool_xy, result);
    }

    fn reachable(&self, point: [f64; 3]) -> bool {
        // The lower actuator switch angle is the operative travel edge during ordinary work.
        self.kinematics.arm_angles(point).is_some_and(|angles| {
            angles.iter().all(|angle| *angle > self.home_angle && *angle < self.kinematics.max_angle_deg)
                && self.kinematics.effector_position(angles).is_some_and(|back| {
                    back.into_iter().zip(point).all(|(value, expected)| (value - expected).abs() <= 1e-6)
                })
        })
    }

    fn evaluate_workspace(&self, request: &DesignRequest, tool_xy: [f64; 2], result: &mut DesignEvaluation) {
        let [sx, sy, sz] = self.spans;
        let [width, depth, height] = request.design.purpose.part_size_mm;
        let axis_points = |span| [-0.5, -0.25, 0.0, 0.25, 0.5].map(|fraction| span * fraction);
        let fits_bounds = width * 0.5 + tool_xy[0].abs() <= sx * 0.5
            && depth * 0.5 + tool_xy[1].abs() <= sy * 0.5
            && height <= sz;
        if !fits_bounds
            || !(0..=8).all(|i| {
                let z = height * f64::from(i) / 8.0;
                axis_points(width).into_iter().all(|x| {
                    axis_points(depth)
                        .into_iter()
                        .all(|y| self.reachable([x - tool_xy[0], y - tool_xy[1], z]))
                })
            })
        {
            result.findings.push(advice::blocking("WIZ_ROTARY_DELTA_WORKSPACE", "architecture", "part",
                "The part and spindle offset exceed the sampled rotary delta workspace. Reduce the part or revise the arm dimensions and switches."));
        }
        let radius_limit = sx.min(sy) * 0.5;
        let headings: Vec<_> = (0..24).map(|i| (f64::from(i) * TAU / 24.0).sin_cos()).collect();
        let radius_at = |z| {
            if !self.reachable([0.0, 0.0, z]) {
                return 0.0;
            }
            let ring = (1..=16)
                .take_while(|i| {
                    let radius = f64::from(*i) * radius_limit / 16.0;
                    headings.iter().all(|(sine, cosine)| self.reachable([radius * cosine, radius * sine, z]))
                })
                .last()
                .unwrap_or(0);
            f64::from(ring) * radius_limit / 16.0
        };
        result.charts.push(DesignChart {
            id: "rotary_delta_workspace_radius".into(),
            label: "Sampled rotary delta workspace".into(),
            x_unit: "mm".into(),
            y_unit: "mm".into(),
            series: (0..=16).map(|i| {
                let z = sz * f64::from(i) / 16.0;
                [z, radius_at(z)]
            }).collect(),
            operating_x: None,
            point_labels: Vec::new(),
            source: format!("{SOURCE} Samples 16 radial rings in 24 directions. Collision and physical clearance are outside the sampled envelope."),
        });
        let mut calibration = estimate(
            "rotary_delta_angular_resolution",
            "Upper-arm angle per motor pulse",
            None,
            (Some(1.0 / self.steps_per_degree), "°"),
            ("rotary_delta_angular_resolution", "1 / steps per degree"),
        );
        calibration
            .inputs
            .push(format!("Shared actuator calibration: {} steps/degree.", self.steps_per_degree));
        calibration.sources.push(SOURCE.into());
        calibration
            .assumptions
            .push("The corresponding tool travel varies with position and arm angle.".into());
        result.estimates.push(calibration);
        let mut capacity = estimate(
            "rotary_delta_physical_capacity",
            "Physical load capacity",
            None,
            (None, "N"),
            ("rotary_delta_physical_capacity", "Requires linkage, joint, drive and structure measurements"),
        );
        capacity.unavailable_reason = Some("Enter measured hardware data outside the workspace check to determine stiffness and safe drive loads.");
        result.estimates.push(capacity);
    }
}
