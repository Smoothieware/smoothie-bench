//! Generation for the pinned moving-tool linear delta arm solution.
use super::{advice, axes::RouterAxis, number, router, DesignChart, DesignEvaluation, DesignRequest};
use crate::{CatalogueFrameClass, CatalogueValue};
use bench_config::definition::{
    ActuatorRole, Attachment, AxisEnd, DeltaKinematics, EndstopBasis, HomeDirection, JointDefinition,
    JointKind, JointValueSource, KinematicsDefinition, Shape, VisualDefinition,
};
use bench_config::MachineDefinition;
use bench_types::{JointId, LinkId};
use std::collections::BTreeMap;

pub(super) const ANGLES: [f64; 3] = [210.0, 330.0, 90.0];
const TOWER: [f32; 4] = [0.20, 0.30, 0.40, 1.0];
const CARRIAGE: [f32; 4] = [0.51, 0.57, 0.61, 1.0];

pub(super) fn supported(architecture: &str) -> bool {
    architecture == "linear_delta_tool_moving"
}

pub(super) struct Geometry {
    pub(super) arm: f64,
    pub(super) radius: f64,
    half_span: [f64; 2],
    pub(super) z_home: f64,
    print_radius: f64,
    tower_top: f64,
}

impl Geometry {
    pub(super) fn read(settings: &BTreeMap<String, CatalogueValue>) -> Option<Self> {
        let arm = number(settings, "arm_length_mm")?;
        let radius = number(settings, "tower_radius_mm")?;
        let half_span = [number(settings, "travel_x_mm")? / 2.0, number(settings, "travel_y_mm")? / 2.0];
        let z_home = number(settings, "travel_z_mm")?;
        if arm <= radius {
            return None;
        }
        let print_radius = half_span[0].min(half_span[1]).min(arm - radius);
        Some(Self { arm, radius, half_span, z_home, print_radius, tower_top: z_home + rise(arm, radius) })
    }

    pub(super) fn required_stroke(&self) -> f64 {
        self.tower_top - rise(self.arm, self.radius + self.print_radius)
    }

    pub(super) fn bottom(&self, stroke: f64) -> f64 {
        self.tower_top - stroke
    }

    /// Radius of the all-direction disk where every carriage can stay between the rails.
    pub(super) fn working_radius(&self, z: f64, bottom: f64) -> f64 {
        let (below_top, above_bottom) = (self.tower_top - z, bottom - z);
        let top_radius =
            if below_top >= self.arm { self.print_radius } else { self.radius - rise(self.arm, below_top) };
        let bottom_radius =
            if above_bottom <= 0.0 { self.print_radius } else { rise(self.arm, above_bottom) - self.radius };
        self.print_radius.min(top_radius).min(bottom_radius).max(0.0)
    }

    pub(super) fn install(
        &self,
        request: &DesignRequest,
        definition: &mut MachineDefinition,
        axes: &[RouterAxis; 3],
        frame: &CatalogueFrameClass,
        result: &mut DesignEvaluation,
    ) {
        let stroke = axes[0].travel_mm;
        let bottom = self.bottom(stroke);
        self.install_tree(definition, frame, &axes[0], bottom);
        definition.kinematics = KinematicsDefinition::Delta(DeltaKinematics {
            arm_length: self.arm,
            tower_radius: self.radius,
            tower_radius_trim: [0.0; 3],
            tower_angle_trim_deg: [0.0; 3],
            carriage_height_offset: [0.0; 3],
            print_radius: self.print_radius,
            effector_offset: [0.0; 2],
        });
        self.install_motion(definition, bottom);
        self.evaluate_workspace(request, bottom, definition, result);
    }

    fn install_tree(
        &self,
        definition: &mut MachineDefinition,
        frame: &CatalogueFrameClass,
        tower_axis: &RouterAxis,
        bottom: f64,
    ) {
        let tree = &mut definition.tree;
        tree.links.retain(|link| matches!(link.link_id.as_str(), "frame" | "table" | "head"));
        let [rail_width, rail_depth] = frame.section_mm;
        let mount = &mut definition.workholding[0];
        // The generator's cutter tip at logical Z=0 coincides with the fixed work plane.
        mount.mount_offset.translation[2] += definition.axes[2].max - definition.axes[2].min;
        let bed_z = mount.mount_offset.translation[2];
        let thickness = frame.plate_thickness_mm;
        let bed_size = [2.0 * self.half_span[0], 2.0 * self.half_span[1], thickness];
        let bed = router::box_visual(bed_size, [0.0, 0.0, bed_z - thickness / 2.0], TOWER);
        mount.footprint = bed.shape.clone();
        let tower_rail_length = tower_axis.rail_mm;
        let mut visual = Vec::<VisualDefinition>::new();
        tree.joints.clear();
        for link in &mut tree.links {
            match link.link_id.as_str() {
                "frame" => link.visual.clear(),
                "table" => {
                    link.visual = vec![bed.clone()];
                    link.collision = vec![router::collision(&bed)];
                    for attachment in &mut link.attachments {
                        if let Attachment::WorkpieceMount { offset, .. } = attachment {
                            *offset = mount.mount_offset;
                        }
                    }
                }
                "head" => {
                    link.origin = head_alignment(link);
                    link.parent_joint = Some(JointId::new("joint_z"));
                }
                _ => {}
            }
        }
        let bed_joint = router::fixed_joint(tree, "frame", "table");
        tree.links.iter_mut().find(|link| link.link_id.as_str() == "table").unwrap().parent_joint =
            Some(bed_joint);
        let plate = tree
            .links
            .iter()
            .find(|link| link.link_id.as_str() == "head")
            .and_then(|head| head.visual.first());
        let lift = plate.map_or(0.0, |body| body.offset.translation[2]);
        let hinge_radius = plate.map_or(0.0, |plate| match plate.shape {
            Shape::TrianglePrism { side, .. } => crate::layout::delta_inradius(side),
            _ => 0.0,
        });
        let rail_middle = f64::midpoint(bottom, self.tower_top) + lift;
        for (tower, angle) in (0u8..3).zip(ANGLES) {
            let (sine, cosine) = angle.to_radians().sin_cos();
            let physical_radius = self.radius + hinge_radius;
            let [x, y] = [cosine * physical_radius, sine * physical_radius];
            visual.push(router::box_visual(
                [rail_width, rail_depth, tower_rail_length],
                [x, y, rail_middle],
                TOWER,
            ));
            let id = format!("carriage_{}", tower + 1);
            let joint = append_joint(
                tree,
                "frame",
                &id,
                [0.0, 0.0, 1.0],
                JointValueSource::DeltaCarriage { tower },
                Some((bottom, self.tower_top)),
            );
            let link = router::link(
                &id,
                Some(joint),
                vec![router::box_visual(
                    [rail_width * 1.2, rail_depth * 1.2, tower_axis.carriage_mm],
                    [x, y, lift],
                    CARRIAGE,
                )],
            );
            tree.links.push(link);
        }
        tree.links.iter_mut().find(|link| link.link_id.as_str() == "frame").unwrap().visual = visual;
        for (index, ((id, parent, child, direction), span)) in [
            ("x", "frame", "x_motion", [1.0, 0.0, 0.0]),
            ("y", "x_motion", "y_motion", [0.0, 1.0, 0.0]),
            ("z", "y_motion", "head", [0.0, 0.0, 1.0]),
        ]
        .into_iter()
        .zip([self.half_span[0], self.half_span[1], self.z_home])
        .enumerate()
        {
            let bounds = if index == 2 { (0.0, span) } else { (-span, span) };
            let joint = append_joint(
                tree,
                parent,
                id,
                direction,
                JointValueSource::SolverOutput { joint: JointId::new(id) },
                Some(bounds),
            );
            if child != "head" {
                tree.links.push(router::link(child, Some(joint), Vec::new()));
            }
        }
    }

    fn install_motion(&self, definition: &mut MachineDefinition, bottom: f64) {
        let z = f64::midpoint(self.z_home, (bottom - rise(self.arm, self.radius)).max(0.0));
        for (index, axis) in definition.axes.iter_mut().enumerate() {
            axis.home_direction = HomeDirection::Max;
            if index == 2 {
                axis.min = 0.0;
                axis.max = self.z_home;
                axis.home_position = self.z_home;
            } else {
                axis.min = -self.half_span[index];
                axis.max = self.half_span[index];
                axis.home_position = 0.0;
            }
        }
        for (index, actuator) in definition.actuators.iter_mut().enumerate() {
            actuator.role = ActuatorRole::Coupled { solver_input: index as u8 };
            definition.power_on.actuator_positions[index].1 = z + rise(self.arm, self.radius);
        }
        for stop in &mut definition.endstops {
            if stop.end == AxisEnd::Max {
                stop.position_basis = EndstopBasis::Actuator;
                stop.actuator = Some(definition.actuators[usize::from(stop.axis.0 as u8 - b'x')].actuator);
                stop.trigger_position = self.tower_top;
            }
        }
    }

    fn evaluate_workspace(
        &self,
        request: &DesignRequest,
        bottom: f64,
        definition: &MachineDefinition,
        result: &mut DesignEvaluation,
    ) {
        let [width, depth, height] = request.design.purpose.part_size_mm;
        let offset = definition
            .tree
            .links
            .iter()
            .find(|link| link.link_id.as_str() == "head")
            .filter(|head| {
                head.visual.first().is_some_and(|plate| matches!(plate.shape, Shape::TrianglePrism { .. }))
            })
            .and_then(|head| {
                head.attachments.iter().find_map(|attachment| match attachment {
                    Attachment::ToolMount { offset, .. } => Some([
                        (offset.translation[0] + head.origin.translation[0]).abs(),
                        (offset.translation[1] - head.origin.translation[1]).abs(),
                    ]),
                    _ => None,
                })
            })
            .unwrap_or([0.0; 2]);
        let part_radius = (width / 2.0 + offset[0]).hypot(depth / 2.0 + offset[1]);
        let at_base = self.working_radius(0.0, bottom);
        let at_top = self.working_radius(height, bottom);
        let available = at_base.min(at_top);
        if height > self.z_home || part_radius > available {
            result.findings.push(advice::blocking("WIZ_DELTA_WORKSPACE", "architecture", "part", format!(
                "The part needs {part_radius:.2} mm of radius through {height:.2} mm of height. The carriage and rod limits provide {available:.2} mm over that range. Reduce the part or increase the usable delta workspace.",
            )));
        }
        let mut series: Vec<_> = (0..=24)
            .map(|i| {
                let z = f64::from(i) * self.z_home / 24.0;
                [z, self.working_radius(z, bottom)]
            })
            .collect();
        if (0.0..=self.z_home).contains(&height)
            && !series.iter().any(|point| point[0].total_cmp(&height).is_eq())
        {
            series.push([height, at_top]);
            series.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        result.charts.push(DesignChart {
            id: "delta_workspace_radius".into(),
            label: "Reachable radius by height above the work plane".into(),
            x_unit: "mm".into(),
            y_unit: "mm".into(),
            series,
            operating_x: None,
            point_labels: Vec::new(),
            source: "Nominal linear delta arm geometry and both carriage travel limits. Interference, tooling and deformation require separate checks.".into(),
        });
    }
}

fn rise(arm: f64, distance: f64) -> f64 {
    ((arm - distance) * (arm + distance)).max(0.0).sqrt()
}

pub(super) fn head_alignment(
    head: &bench_config::definition::LinkDefinition,
) -> bench_config::definition::Transform {
    use bench_config::definition::{Shape, Transform};
    if let Some(plate) =
        head.visual.first().filter(|plate| matches!(plate.shape, Shape::TrianglePrism { .. }))
    {
        // The triangle's sides face the towers at 210°, 330° and 90° in the firmware frame.
        return Transform {
            translation: [0.0, plate.offset.translation[1], 0.0],
            rotation_euler_deg: [0.0, 0.0, 180.0],
        };
    }
    let [x, y] = head
        .attachments
        .iter()
        .find_map(|attachment| match attachment {
            Attachment::ToolMount { offset, .. } => Some([-offset.translation[0], -offset.translation[1]]),
            _ => None,
        })
        .unwrap_or([0.0; 2]);
    Transform { translation: [x, y, 0.0], ..Transform::default() }
}

fn append_joint(
    tree: &mut bench_config::KinematicTreeDefinition,
    parent: &str,
    label: &str,
    axis: [f64; 3],
    value_source: JointValueSource,
    limits: Option<(f64, f64)>,
) -> JointId {
    let joint_id = JointId::new(format!("joint_{label}"));
    tree.joints.push(JointDefinition {
        joint_id: joint_id.clone(),
        parent_link: LinkId::new(parent),
        kind: JointKind::Prismatic,
        axis_in_parent: axis,
        value_source,
        limits,
        scale: 1.0,
        offset: 0.0,
    });
    joint_id
}
