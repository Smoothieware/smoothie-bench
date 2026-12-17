//! Moving-gantry and moving-table Cartesian mill generation.
pub(crate) use super::router_parts::box_visual;
use super::router_parts::{beam_charts, capability, moving_joint, starting_cutter, transform};
pub(super) use super::router_parts::{collision, fixed_joint, link};
use super::{
    advice, axes, base_definition, electronics, number, touch_probe, DesignEvaluation, DesignReachArea,
    tools::{self, Device, ToolSet},
    DesignRequest, ResolvedTool,
};
use crate::{Catalogue, CatalogueFrameClass, CatalogueValue};
use bench_config::definition::{
    Attachment, AxisEnd, EndstopBasis, EndstopDefinition, InputDefinition, InputId, InputKind,
    KinematicTreeDefinition, ProcessKind, ProcessSelection, Transform, WorkholdingDefinition, WorkholdingKind,
};
use bench_config::tool_library::{ToolDefinition, ToolLibrary};
use bench_config::MachineDefinition;
use bench_types::{LinkId, MachineId, ToolId};
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

const FRAME: [f32; 4] = [0.20, 0.26, 0.31, 1.0];
const TABLE: [f32; 4] = [0.45, 0.48, 0.50, 1.0];
const MOTION: [f32; 4] = [0.24, 0.42, 0.54, 1.0];
const HEAD: [f32; 4] = [0.62, 0.66, 0.70, 1.0];

/// Architectures whose table carries the part along Y under a fixed gantry.
const MOVING_TABLE: [&str; 3] = ["fixed_gantry_moving_table", "bed_slinger", super::trunnion::TRUNNION];

pub(super) fn supports(architecture: &str) -> bool {
    matches!(
        architecture,
        "router_gantry_single_y" | "c_frame_column_mill" | super::coupled::COREXY | super::scara::MORGAN
    ) || MOVING_TABLE.contains(&architecture)
}

pub(super) fn is_column_mill(design: &bench_config::definition::design::MachineDesign) -> bool {
    design.architecture.as_ref().is_some_and(|choice| choice.catalogue_id == "c_frame_column_mill")
}

pub(super) fn part_moves_y(design: &bench_config::definition::design::MachineDesign) -> bool {
    is_column_mill(design)
        || design
            .architecture
            .as_ref()
            .is_some_and(|choice| MOVING_TABLE.contains(&choice.catalogue_id.as_str()))
}

pub(super) fn frame_footprint(
    design: &bench_config::definition::design::MachineDesign,
    frame: &CatalogueFrameClass,
    axes: &[axes::RouterAxis; 3],
) -> [f64; 2] {
    let [x, y, _] = axes;
    [
        x.rail_mm + frame.section_mm[0] + if is_column_mill(design) { x.travel_mm } else { 0.0 },
        y.rail_mm + if part_moves_y(design) { y.travel_mm } else { 0.0 },
    ]
}

/// Travel, command resolution and isolated beam estimates for one router.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[allow(missing_docs)]
pub struct RouterCapability {
    pub travel_mm: [f64; 3],
    pub rail_lengths_mm: [f64; 3],
    pub resolution_mm: [f64; 3],
    pub configured_speed_mm_s: [f64; 3],
    pub configured_acceleration_mm_s2: [f64; 3],
    pub spindle_mass_kg: Option<f64>,
    pub spindle_power_w: Option<f64>,
    pub gantry_beam_mass_kg: Option<f64>,
    pub gantry_beam_stiffness_n_per_mm: Option<[f64; 3]>,
    pub physical_speed_mm_s: Option<f64>,
    pub tool_tip_deflection_mm: Option<f64>,
    pub notes: Vec<String>,
}

pub(super) fn generate(
    request: &DesignRequest,
    machine_id: MachineId,
    catalogue: &Catalogue,
    set: &ToolSet<'_, '_>,
    frame: &CatalogueFrameClass,
    settings: &BTreeMap<String, CatalogueValue>,
    result: &mut DesignEvaluation,
) {
    let tool = set.devices[0];
    let probe = set.probe;
    let tools = (tool, probe);
    let delta = if request
        .design
        .architecture
        .as_ref()
        .is_some_and(|choice| super::linear_delta::supported(&choice.catalogue_id))
    {
        let Some(geometry) = super::linear_delta::Geometry::read(settings) else {
            result.findings.push(advice::blocking(
                "WIZ_DELTA_GEOMETRY",
                "architecture",
                "arms",
                "The delta link length must exceed the tower radius to reach its centered home position.",
            ));
            return;
        };
        Some(geometry)
    } else {
        None
    };
    let rotary = if request
        .design
        .architecture
        .as_ref()
        .is_some_and(|choice| choice.catalogue_id == super::rotary_delta::MOVING_TOOL)
    {
        match super::rotary_delta::Geometry::read(request, settings) {
            Ok(geometry) => Some(geometry),
            Err(message) => {
                result.findings.push(advice::blocking(
                    "WIZ_ROTARY_DELTA_GEOMETRY",
                    "architecture",
                    "arms",
                    message,
                ));
                return;
            }
        }
    } else {
        None
    };
    let resolved = if let Some(geometry) = &delta {
        axes::resolve_towers(
            &request.design,
            frame,
            catalogue,
            settings,
            geometry.required_stroke(),
            &mut result.findings,
        )
    } else {
        axes::resolve(&request.design, frame, catalogue, settings, &mut result.findings)
    };
    let Some(mut axes) = resolved else {
        return;
    };
    if rotary.is_none() {
        result.axis_choices = match &delta {
            Some(geometry) => axes::tower_choices(&request.design, frame, geometry.required_stroke()),
            None => axes::choices(&request.design, frame, settings),
        };
    }
    if let Some(geometry) = &rotary {
        geometry.prepare_axes(&mut axes);
    }
    let architecture = request.design.architecture.as_ref().map_or("", |choice| choice.catalogue_id.as_str());
    let scara = if architecture == super::scara::MORGAN {
        match super::scara::Geometry::read(settings, [axes[0].travel_mm, axes[1].travel_mm]) {
            Ok(geometry) => Some(geometry),
            Err(message) => {
                result.findings.push(advice::blocking("WIZ_SCARA_REACH", "architecture", "arms", message));
                return;
            }
        }
    } else {
        None
    };
    if scara.is_some() {
        // Homing a Morgan arm needs angle switches; none are placed, so no endstop pins are asked for.
        for axis in &mut axes {
            axis.endstop_min = bench_config::definition::design::EndstopChoice::None;
            axis.endstop_max = bench_config::definition::design::EndstopChoice::None;
        }
    }
    let trunnion = architecture == super::trunnion::TRUNNION;
    let spindle_pins =
        axes.each_ref().map(|axis| (axis.name, axis.endstop_min.clone(), axis.endstop_max.clone()));
    let mut devices = Vec::new();
    for (index, tool) in set.devices.iter().enumerate() {
        let Some(role) = tools::role(tool) else { return };
        let limits = if role == tools::ToolRole::Spindle {
            let Some(limits) = tools::spindle_limits(tool, &mut result.findings) else { return };
            Some(limits)
        } else {
            None
        };
        let extruder = devices.iter().filter(|row: &&Device<'_, '_>| row.role == tools::ToolRole::Extruder).count();
        devices.push(Device { tool, role, index, extruder, limits });
    }
    let wiring_needs: Vec<_> =
        devices.iter().map(|device| (device.tool.choice, device.role.wiring())).collect();
    let wiring =
        electronics::solve(&request.design.electronics, &spindle_pins, (&wiring_needs, probe.map(|row| row.choice)), if trunnion { 6 } else { 3 }, &set.outputs, &mut result.findings);
    let library = ToolLibrary::builtin();
    let chosen = request.design.starting_tool.as_deref();
    let cutter_for = |device: &Device<'_, '_>| {
        device.limits.and_then(|limits| starting_cutter(&library, chosen, limits.collet_mm))
    };
    let cutter = cutter_for(&devices[0]);
    if let (Some(_), Some(_), None) = (chosen, devices[0].limits, cutter) {
        result.findings.push(advice::blocking(
            "WIZ_STARTING_TOOL",
            "material",
            "starting_tool",
            "The starting tool is not a built-in cutter that fits the spindle collet.",
        ));
        return;
    }
    let head = &request.design.heads[0];
    let mounting = crate::layout::tool_transform(head, tool);
    let outline = result.plate_outlines.first();
    let mut definition =
        build_definition(request, machine_id, tool, frame, &axes, (mounting, outline), cutter);
    emit_motion(&mut definition, &axes, &wiring);
    if architecture == super::coupled::COREXY {
        super::coupled::install(&mut definition);
    }
    if let Some(geometry) = &scara {
        geometry.install(&mut definition, axes.each_ref().map(|axis| axis.travel_mm));
        result.findings.push(super::scara::assumptions(&request.design));
    }
    if trunnion {
        super::trunnion::install(&mut definition);
    }
    // The point the side camera looks at: the tip of the starting tool.
    let aim = [mounting.translation[0], mounting.translation[1], mounting.translation[2] + crate::layout::contact_offset(tool)];
    for device in &devices {
        tools::attach(&mut definition, head, device, cutter_for(device), aim);
    }
    if let Some(geometry) = &delta {
        geometry.install(request, &mut definition, &axes, frame, result);
        super::delta_head::evaluate(request, geometry, geometry.bottom(axes[0].travel_mm), tools, result);
    }
    if let Some(geometry) = &rotary {
        geometry.install(request, &mut definition, frame, result);
    }
    if delta.is_none() && rotary.is_none() {
        super::screw_chart::evaluate(&request.design, &axes, &result.axis_choices, catalogue, &mut result.charts, &mut result.findings);
    }
    super::changer::install(&mut definition, &set.changers, &devices, &mut result.findings);
    super::accessories::install(&mut definition, &set.outputs, &wiring, &mut result.findings);
    if let Some(probe) = probe {
        touch_probe::add(head, probe, &wiring, &mut definition, &mut result.findings);
    }
    let spindle = &tool.choice.tool_instance_id;
    let mut is_speed_mapped = true;
    for device in &devices {
        is_speed_mapped &= tools::emit(&mut definition, device, &wiring);
        if device.role == tools::ToolRole::VisualOnly {
            result.findings.push(advice::warning(
                &request.design,
                ("WIZ_TOOL_UNSIMULATED", "tools"),
                &device.tool.choice.tool_instance_id,
                format!("{} is drawn on the head; the bench does not simulate its action.", device.tool.entry.name),
                &serde_json::json!(device.tool.entry.id),
                vec!["The catalogue marks this tool as preview geometry only.".into()],
                None,
            ));
        }
    }
    if devices.len() > 1 {
        result.findings.push(advice::warning(
            &request.design,
            ("WIZ_TOOL_OFFSETS", "layout"),
            "tools",
            "The bench models each tool at its plate position. The board needs matching tool offsets in its G-code to place them."
                .into(),
            &serde_json::json!(devices.len()),
            vec!["One G-code program addresses every tool through the first tool's position.".into()],
            None,
        ));
    }
    let has_probe = !definition.probes.is_empty();
    if has_probe {
        definition.processes.push(ProcessSelection { process: ProcessKind::Probing, tool_mount: None });
    }
    let travel = axes.each_ref().map(|axis| axis.travel_mm);
    if delta.is_some() {
        let mut row = capability(frame, &axes, tool, false);
        row.travel_mm = std::array::from_fn(|index| definition.axes[index].max - definition.axes[index].min);
        row.notes = vec![
            "Cartesian spans are coordinate limits. Use the height and radius chart for the actual reachable workspace.".into(),
            "Resolution and rail lengths describe carriages. Reach estimates use nominal dimensions. Physical speed and stiffness need measured components.".into(),
        ];
        result.capability = Some(row);
    } else if rotary.is_none() && devices[0].role != tools::ToolRole::Spindle {
        result.capability = Some(capability(frame, &axes, tool, !is_column_mill(&request.design)));
        result.reach_areas.push(DesignReachArea {
            tool_instance_id: spindle.clone(),
            min_mm: [mounting.translation[0], mounting.translation[1]],
            max_mm: [travel[0] + mounting.translation[0], travel[1] + mounting.translation[1]],
        });
    } else if rotary.is_none() {
        if !is_column_mill(&request.design) {
            result.charts.extend(beam_charts(frame, axes[0].rail_mm, request.design.purpose.tolerance_mm));
        }
        result.capability = Some(capability(frame, &axes, tool, !is_column_mill(&request.design)));
        let (estimates, mass_charts) = super::physics::evaluate(
            request,
            &definition,
            catalogue,
            frame,
            (&axes, &result.axis_choices),
            tools,
            cutter,
        );
        for row in &estimates {
            let (Some(axis_name), Some(margin), Some(torque)) = (row.axis.as_deref(), row.margin, row.value) else { continue };
            if row.id != "ideal_motor_torque_known" || margin >= 0.0 {
                continue;
            }
            result.findings.push(super::advice::warning(
                &request.design,
                ("WIZ_MOTOR_TORQUE_LOW", "axes"),
                axis_name,
                format!(
                    "The {} motor's holding torque is {:.2} N·m below the {torque:.2} N·m the known moving mass needs, so it could not hold it still; choose a larger motor or a drive with more reduction.",
                    axis_name.to_uppercase(),
                    -margin
                ),
                &serde_json::json!([axis_name, (torque * 1000.0).round(), (margin * 1000.0).round()]),
                row.sources.clone(),
                None,
            ));
        }
        result.estimates.extend(estimates);
        result.charts.extend(mass_charts);
        result.reach_areas.push(DesignReachArea {
            tool_instance_id: spindle.clone(),
            min_mm: [mounting.translation[0], mounting.translation[1]],
            max_mm: [travel[0] + mounting.translation[0], travel[1] + mounting.translation[1]],
        });
        super::router_rules::evaluate(
            &request.design,
            tool,
            &axes,
            frame,
            cutter.is_some(),
            has_probe,
            &result.estimates,
            &mut result.findings,
        );
    }
    result.wiring = Some(wiring);
    result.kinematic_tree = definition.tree.clone();
    result.definition_findings = bench_config::validate(&definition, &[]);
    result.ready = is_speed_mapped
        && !result.findings.iter().any(super::DesignFinding::blocks_write)
        && !result.definition_findings.iter().any(bench_config::DefinitionFinding::is_error);
    if result.ready {
        super::persistence::record_generated_fields(&mut definition);
    }
    result.definition_preview = Some(definition);
}

fn build_definition(
    request: &DesignRequest,
    machine_id: MachineId,
    tool: &ResolvedTool<'_>,
    frame: &CatalogueFrameClass,
    axes: &[axes::RouterAxis; 3],
    plate: (Transform, Option<&crate::layout::DesignPlateOutline>),
    cutter: Option<&ToolDefinition>,
) -> MachineDefinition {
    let (mounting, outline) = plate;
    let mut tree =
        KinematicTreeDefinition { root: LinkId::new("frame"), links: Vec::new(), joints: Vec::new() };
    let [x, y, z] = axes.each_ref();
    let [beam_depth, beam_height] = frame.section_mm;
    let tool_body_height = number(&tool.part.values, "body_height_mm").unwrap_or(beam_height);
    let mount_z = crate::layout::contact_offset(tool) + mounting.translation[2];
    // The table sits one tool length below the travel, whether the tool is a cutter or the plotter's pen.
    let pen_length = || ToolLibrary::builtin().get(&ToolId::new("pen_black_05")).map(|pen| pen.length_mm);
    let tool_length = cutter
        .map(|tool| tool.length_mm)
        .or_else(|| (tool.entry.id == "pen_servo_lift").then(pen_length).flatten());
    let table_top = -z.travel_mm + mount_z - tool_length.unwrap_or(0.0);
    let deck_size = [x.rail_mm, y.rail_mm, frame.plate_thickness_mm];
    let deck_center = [x.travel_mm / 2.0, y.travel_mm / 2.0, table_top - deck_size[2] / 2.0];
    let column_mill = is_column_mill(&request.design);
    let moving_table = part_moves_y(&request.design);
    let x_table_stroke = if column_mill { x.travel_mm } else { 0.0 };
    let table_stroke = if moving_table { y.travel_mm } else { 0.0 };
    let beam_z = tool_body_height / 2.0;
    let side_height = (beam_z - table_top).max(beam_height);
    let frame_bottom = table_top - deck_size[2];
    tree.links.push(link(
        "frame",
        None,
        vec![box_visual(
            [x.rail_mm + x_table_stroke, y.rail_mm + table_stroke, beam_height],
            [
                deck_center[0] - x_table_stroke / 2.0,
                deck_center[1] - table_stroke / 2.0,
                frame_bottom - beam_height / 2.0,
            ],
            FRAME,
        )],
    ));

    let table_joint = if column_mill {
        let saddle = moving_joint(&mut tree, "frame", "saddle", y, [0.0, -1.0, 0.0]);
        tree.links.push(link(
            "saddle",
            Some(saddle),
            vec![box_visual(
                [deck_size[0] - x_table_stroke, deck_size[1], beam_height / 2.0],
                [deck_center[0] - x_table_stroke / 2.0, deck_center[1], frame_bottom - beam_height / 4.0],
                MOTION,
            )],
        ));
        moving_joint(&mut tree, "saddle", "table", x, [-1.0, 0.0, 0.0])
    } else if moving_table {
        // Firmware Y increases tool coordinates in the part frame. The table therefore moves toward -Y.
        moving_joint(&mut tree, "frame", "table", y, [0.0, -1.0, 0.0])
    } else {
        fixed_joint(&mut tree, "frame", "table")
    };
    let table_visual = box_visual(deck_size, deck_center, TABLE);
    let mut table = link("table", Some(table_joint), vec![table_visual.clone()]);
    table.collision.push(collision(&table_visual));
    let stock_datum = transform([0.0, 0.0, table_top]);
    table
        .attachments
        .push(Attachment::WorkpieceMount { mount_id: "table_mount".into(), offset: stock_datum });
    tree.links.push(table);

    let head_parent =
        if column_mill {
            let column = fixed_joint(&mut tree, "frame", "column");
            tree.links.push(link(
                "column",
                Some(column),
                vec![box_visual(
                    [beam_depth, beam_depth, side_height],
                    [0.0, -beam_depth, table_top + side_height / 2.0],
                    MOTION,
                )],
            ));
            "column"
        } else {
            let gantry_joint = if moving_table {
                fixed_joint(&mut tree, "frame", "gantry")
            } else {
                moving_joint(&mut tree, "frame", "gantry", y, [0.0, 1.0, 0.0])
            };
            let x_position = x.travel_mm / 2.0;
            let post_positions = [x_position - x.rail_mm / 2.0, x_position + x.rail_mm / 2.0];
            let posts_z = table_top + side_height / 2.0;
            let mut gantry = vec![box_visual(
                [x.rail_mm + beam_depth, beam_depth, beam_height],
                [x_position, -beam_depth, beam_z],
                MOTION,
            )];
            gantry.extend(post_positions.map(|px| {
                box_visual([beam_depth, beam_depth, side_height], [px, -beam_depth, posts_z], MOTION)
            }));
            tree.links.push(link("gantry", Some(gantry_joint), gantry));

            let carriage_joint = moving_joint(&mut tree, "gantry", "x_carriage", x, [1.0, 0.0, 0.0]);
            let carriage_height = z.rail_mm + tool_body_height / 2.0;
            tree.links.push(link(
                "x_carriage",
                Some(carriage_joint),
                vec![box_visual(
                    [beam_depth, beam_depth / 2.0, carriage_height],
                    [0.0, -beam_depth / 2.0, beam_z - carriage_height / 2.0],
                    MOTION,
                )],
            ));
            "x_carriage"
        };
    let head_joint = moving_joint(&mut tree, head_parent, "head", z, [0.0, 0.0, 1.0]);
    let thickness = request.design.heads[0].plate.thickness_mm;
    let plate = crate::layout::bounding_visual(outline, thickness, HEAD);
    let mut head = link("head", Some(head_joint), vec![plate.clone()]);
    head.collision.push(collision(&plate));
    tree.links.push(head);

    let mut definition = base_definition(request, machine_id, tree);
    definition.workholding.push(WorkholdingDefinition {
        workholding_id: "table".into(),
        kind: WorkholdingKind::Table,
        attached_to: LinkId::new("table"),
        footprint: table_visual.shape,
        conductive: true,
        mount_offset: stock_datum,
    });
    definition
}

fn emit_motion(
    definition: &mut MachineDefinition,
    axes: &[axes::RouterAxis; 3],
    wiring: &electronics::DesignWiring,
) {
    let actuators: Vec<_> = axes.iter().filter(|a| a.servo).map(|a| a.actuator.actuator.0).collect();
    if !actuators.is_empty() {
        definition.inputs.push(InputDefinition {
            input_id: InputId::new("servo_alarm".to_owned()),
            pin: bench_config::definition::PinRef::new("PJ8"),
            active_level: true,
            latency_us: None,
            kind: InputKind::ServoAlarm { actuators },
        });
    }
    for axis in axes {
        definition.axes.push(axis.axis.clone());
        definition.actuators.push(axis.actuator.clone());
        definition
            .power_on
            .actuator_positions
            .push((axis.actuator.actuator, f64::midpoint(axis.axis.min, axis.axis.max)));
        for (end, trigger) in [(AxisEnd::Min, axis.axis.min), (AxisEnd::Max, axis.axis.max)] {
            let Some(pin) = wiring.pin_assignments.get(&electronics::endstop_key(axis.name, end)) else {
                continue;
            };
            let end_name = if end == AxisEnd::Min { "min" } else { "max" };
            let id = format!("{}_{end_name}", axis.name);
            let input_id = InputId::new(id.clone());
            definition.inputs.push(InputDefinition {
                input_id: input_id.clone(),
                pin: pin.clone(),
                active_level: true,
                latency_us: None,
                kind: InputKind::Endstop { endstop_id: id.clone() },
            });
            definition.endstops.push(EndstopDefinition {
                endstop_id: id,
                axis: axis.axis.axis_id,
                end,
                input: input_id,
                config_instance: Some(format!("{end_name}{}", axis.name)),
                trigger_position: trigger,
                hysteresis: 0.05,
                position_basis: EndstopBasis::Axis,
                actuator: None,
            });
        }
    }
}
