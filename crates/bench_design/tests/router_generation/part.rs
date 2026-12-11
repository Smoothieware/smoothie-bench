//! Part of `router_generation`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
pub(super) fn linear_delta_generates_coupled_towers_and_checks_reach() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.purpose.part_size_mm = [20.0, 100.0, 50.0];
    let mut architecture = request.design.architecture.take().unwrap();
    architecture.catalogue_id = "linear_delta_tool_moving".into();
    architecture.params.insert("tower_radius_mm".into(), DesignParamValue::Number(100.0));
    architecture.params.insert("arm_length_mm".into(), DesignParamValue::Number(250.0));
    request.design.architecture = Some(architecture);
    let draft = evaluate(&request, &catalogue);
    assert!(draft.ready, "{:?} {:?}", draft.findings, draft.definition_findings);
    let definition = draft.definition_preview.as_ref().unwrap();
    assert!(matches!(definition.kinematics, bench_config::definition::KinematicsDefinition::Delta(_)));
    assert!(definition.endstops.iter().all(|stop| stop.actuator.is_some()));
    assert!(definition.axes.iter().all(|axis| axis.home_direction == HomeDirection::Max));
    assert_eq!(definition.endstops.len(), 3);
    let heights: Vec<_> = definition.endstops.iter().map(|stop| stop.trigger_position).collect();
    assert!(heights.windows(2).all(|pair| pair[0] == pair[1]));
    assert!((heights[0] - (240.0 + 52_500.0_f64.sqrt())).abs() < 1e-8);
    assert_eq!(
        definition
            .tree
            .joints
            .iter()
            .filter(|joint| matches!(joint.value_source, JointValueSource::DeltaCarriage { .. }))
            .count(),
        3
    );
    let ini = generate_config(definition, &BoardId::from_index(0)).unwrap();
    assert!(ini.contains("arm_solution = linear_delta"), "{ini}");
    assert!(ini.contains("common.delta_homing = true"), "{ini}");
    assert!(draft.charts.iter().any(|chart| chart.id == "delta_workspace_radius"));
    let tower_setup = propose_axis(
        &DesignAxisRequest { request: request.clone(), axis_group: "towers".into() },
        &catalogue,
    )
    .and_then(|proposal| proposal.current)
    .unwrap()
    .axis;
    let mut lower_limit = request.clone();
    lower_limit.design.axes.push(AxisDesign { travel_mm: 100.0, ..tower_setup });
    let too_short = evaluate(&lower_limit, &catalogue);
    assert!(!too_short.ready && too_short.findings.iter().any(|f| f.finding.code == "WIZ_DELTA_WORKSPACE"));
    assert!(!draft.findings.iter().any(|row| row.finding.code == "WIZ_DELTA_REACH"));
    // The back tower is at (0, 100). The opposite corner is (10, -50).
    let reach = 22_600.0_f64.sqrt();
    let tip = draft.estimates.iter().find(|row| row.id == "delta_horizontal_reach").unwrap();
    assert!((tip.value.unwrap() - reach).abs() < 1e-8);
    let gain = draft.estimates.iter().find(|row| row.id == "delta_horizontal_gain").unwrap().value.unwrap();
    assert!((gain - reach / 39_900.0_f64.sqrt()).abs() < 1e-8);
    let architecture = request.design.architecture.as_mut().unwrap();
    architecture.params.insert("arm_length_mm".into(), DesignParamValue::Number(150.0));
    let draft = evaluate(&request, &catalogue);
    assert!(!draft.ready && draft.findings.iter().any(|row| row.finding.code == "WIZ_DELTA_REACH"));
    let gain = draft.estimates.iter().find(|row| row.id == "delta_horizontal_gain").unwrap();
    assert!(gain.value.is_none() && gain.unavailable_reason.is_some());
    request.design.architecture.as_mut().unwrap().catalogue_id = "linear_delta_part_moving".into();
    let draft = evaluate(&request, &catalogue);
    assert!(draft.findings.iter().any(|row| row.finding.code == "WIZ_FIRMWARE_KINEMATICS"));
    assert!(!draft.ready && draft.definition_preview.is_none());
}

#[test]
pub(super) fn delta_triangle_centres_the_spindle_and_reserves_the_hinges() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.architecture.as_mut().unwrap().catalogue_id = "linear_delta_tool_moving".into();
    let head = &mut request.design.heads[0];
    head.plate.shape = PlateShape::DeltaTriangle { side: 180.0 };
    head.placements.clear();
    let proposal = propose_layout(&request, &request.design.heads[0].head_id, &catalogue).unwrap();
    assert_eq!(proposal.placements.len(), 1);
    assert_eq!(proposal.placements[0].position_mm[0], 0.0);
    assert!((proposal.placements[0].position_mm[1] - 30.0 * 3.0_f64.sqrt()).abs() < 1e-8);
    assert!(proposal.findings.is_empty(), "{:?}", proposal.findings);
    let normal = evaluate(&request, &catalogue);
    assert!(normal.ready, "{:?} {:?}", normal.findings, normal.definition_findings);
    assert_eq!(normal.plate_outlines[0].perimeter_mm.len(), 3);
    let definition = normal.definition_preview.unwrap();
    let head = definition.tree.links.iter().find(|link| link.link_id.as_str() == "head").unwrap();
    assert!(matches!(head.visual[0].shape, Shape::TrianglePrism { side, .. } if side == 180.0));
    assert!(normal.estimates.iter().any(|row| row.id == "delta_ideal_yaw_stiffness" && row.value.is_none()));
    let mut placement = proposal.placements[0].clone();
    placement.position_mm = [0.0, 42.0];
    request.design.heads[0].placements = vec![placement];
    let limits = evaluate(&request, &catalogue);
    assert!(limits.findings.iter().any(|finding| finding.finding.code == "WIZ_DELTA_HINGE_CLEARANCE"));
    request.design.heads[0].delta_linkage = Some(DeltaHeadLinkage {
        rod_diameter_mm: Some(12.0),
        hinge_spacing_mm: Some(34.0),
        rod_area_mm2: Some(50.0),
        rod_modulus_gpa: Some(70.0),
    });
    request.design.heads[0].placements[0].position_mm[1] = 18.0;
    let analysed = evaluate(&request, &catalogue);
    let lateral = analysed.estimates.iter().find(|row| row.id == "delta_ideal_lateral_stiffness").unwrap();
    assert!((lateral.value.unwrap() - 8_750.0).abs() < 1e-8, "{lateral:?}");
    let yaw = analysed.estimates.iter().find(|row| row.id == "delta_ideal_yaw_stiffness").unwrap();
    assert!((yaw.value.unwrap() - 5057.5).abs() < 1e-8, "{yaw:?}");
    assert_eq!(
        analysed.findings.iter().filter(|row| row.finding.code == "WIZ_DELTA_ARM_INTERFERENCE").count(),
        1
    );
}

#[test]
pub(super) fn expert_values_and_independent_wizard_changes_merge() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let mut stored = evaluate(&request, &catalogue).definition_preview.unwrap();
    stored.description = "My shop notes".into();
    stored.axes[0].max_speed = 12.5;
    stored.tree.links[0].visual[0].color = [0.2, 0.3, 0.4, 1.0];
    request
        .design
        .architecture
        .as_mut()
        .unwrap()
        .params
        .insert("travel_x_mm".into(), DesignParamValue::Number(505.5));
    let generated = evaluate(&request, &catalogue).definition_preview.unwrap();
    let rebuilt = preserve_expert_edits(&stored, generated.clone()).unwrap();
    assert_eq!(rebuilt.description, stored.description);
    assert_eq!(rebuilt.axes[0].max_speed, 12.5);
    assert_eq!(rebuilt.axes[0].max, 505.5);
    assert_eq!(rebuilt.tree.links[0].visual, stored.tree.links[0].visual);
    assert_eq!(rebuilt.tree.links[1].visual, generated.tree.links[1].visual);
    assert!(validate(&rebuilt, &[]).is_empty());
}

#[test]
pub(super) fn layout_validates_catalogue_dimensions_and_does_not_mutate_answers() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.heads[0].placements.push(ToolPlacement {
        tool_instance_id: "spindle".into(),
        position_mm: [500.0, 500.0],
        rotation_deg: 0.0,
        side: PlateSide::Front,
    });
    let current = evaluate(&request, &catalogue);
    assert!(current.findings.iter().any(|row| row.finding.code == "WIZ_PLATE_OVERHANG"));
    let proposal = propose_layout(&request, "main", &catalogue).unwrap();
    assert!(proposal.findings.is_empty(), "{:#?}", proposal.findings);
    assert_eq!(request.design.heads[0].placements[0].position_mm, [500.0, 500.0]);
    request.design.heads[0].placements = proposal.placements;
    assert!(!evaluate(&request, &catalogue)
        .findings
        .iter()
        .any(|row| row.finding.code == "WIZ_PLATE_OVERHANG"));
}

#[test]
pub(super) fn manual_pin_assignments_cannot_share_the_gpio_behind_a_pwm_channel() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request
        .design
        .electronics
        .pin_assignments
        .insert("tool.spindle.enable".into(), bench_config::definition::PinRef::new("PE11"));
    request
        .design
        .electronics
        .pin_assignments
        .insert("tool.spindle.speed".into(), bench_config::definition::PinRef::new("PWM1_2"));
    let result = evaluate(&request, &catalogue);
    assert!(!result.ready);
    assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_PIN_INVALID"));
}

#[test]
pub(super) fn rotary_delta_uses_angular_home_and_a_cartesian_workspace() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.purpose.part_size_mm = [20.0, 20.0, 14.0];
    request.design.architecture = Some(bench_config::definition::design::ArchitectureChoice {
        catalogue_id: "rotary_delta_tool_moving".into(),
        params: [("travel_x_mm", 40.0), ("travel_y_mm", 40.0), ("travel_z_mm", 25.0)]
            .into_iter()
            .map(|(key, value)| (key.into(), DesignParamValue::Number(value)))
            .collect(),
    });
    request.design.heads[0].plate.shape = PlateShape::DeltaTriangle { side: 131.636 };
    let draft = evaluate(&request, &catalogue);
    assert!(draft.ready, "{:?} {:?}", draft.findings, draft.definition_findings);
    let definition = draft.definition_preview.as_ref().unwrap();
    assert!(matches!(definition.kinematics, bench_config::definition::KinematicsDefinition::RotaryDelta(_)));
    assert!(definition.axes[2].max > 25.0 && definition.axes[2].home_position == definition.axes[2].max);
    assert_eq!(definition.endstops.len(), 3);
    assert!(definition.endstops.iter().all(|stop| stop.actuator.is_some() && stop.trigger_position < 0.0));
    let ini = generate_config(definition, &BoardId::from_index(0)).unwrap();
    assert!(ini.contains("arm_solution = rotary_delta"), "{ini}");
    assert!(ini.contains("common.rdelta_homing = true"), "{ini}");
    assert_eq!(ini.matches("homing_direction = home_to_max").count(), 3, "{ini}");
    assert_eq!(ini.matches("homing_position = -38").count(), 3, "{ini}");
    assert!(definition
        .actuators
        .iter()
        .all(|actuator| actuator.unit == bench_config::definition::ActuatorUnit::Degree));
    assert_eq!(
        definition
            .tree
            .joints
            .iter()
            .filter(|joint| matches!(joint.value_source, JointValueSource::RotaryDeltaArm { .. })
                && joint.kind == JointKind::Revolute)
            .count(),
        3
    );
    assert!(draft.charts.iter().any(|chart| chart.id == "rotary_delta_workspace_radius"));
    request.design.purpose.part_size_mm[0] = 100.0;
    let rejected = evaluate(&request, &catalogue);
    assert!(
        !rejected.ready
            && rejected.findings.iter().any(|finding| finding.finding.code == "WIZ_ROTARY_DELTA_WORKSPACE")
    );
    request.design.architecture = Some(bench_config::definition::design::ArchitectureChoice {
        catalogue_id: "rotary_delta_part_moving".into(),
        params: BTreeMap::new(),
    });
    let rejected = evaluate(&request, &catalogue);
    assert!(
        !rejected.ready
            && rejected.findings.iter().any(|finding| finding.finding.code == "WIZ_FIRMWARE_KINEMATICS")
    );
}

#[test]
fn every_example_design_is_ready_and_its_generated_config_checks_clean() {
    let catalogue = Catalogue::built_in().unwrap();
    let examples = bench_design::golden_designs(&catalogue);
    assert_eq!(examples.len(), 16);
    let mut failures = Vec::new();
    for example in examples {
        let result = evaluate(&example.request, &catalogue);
        if !result.ready {
            failures.push(format!("{}: {:?} {:?}", example.id, result.findings, result.definition_findings));
            continue;
        }
        let definition = result.definition_preview.unwrap();
        assert!(validate(&definition, &[]).is_empty(), "{}", example.id);
        match generate_config(&definition, &BoardId::from_index(0)) {
            Ok(text) => {
                let board_id = BoardId::from_index(0);
                let generated = ConfigDocument::parse_str(&text);
                let report = check_compatibility(
                    &definition,
                    &[BoardInputs {
                        board_id: &board_id,
                        config: ConfigInput::Present(&generated),
                        card_empty: false,
                        simulation: None,
                        config_override: None,
                        declared: None,
                        booted_hashes: None,
                    }],
                );
                if report.summary.errors != 0 {
                    failures.push(format!("{}: {:?}", example.id, report.findings));
                }
            }
            Err(error) => failures.push(format!("{}: {error}", example.id)),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn example(id: &str) -> bench_config::MachineDefinition {
    let catalogue = Catalogue::built_in().unwrap();
    let preset = bench_design::golden_designs(&catalogue).into_iter().find(|row| row.id == id).unwrap();
    evaluate(&preset.request, &catalogue).definition_preview.unwrap()
}

#[test]
fn the_hybrid_head_carries_a_spindle_and_an_extruder_with_their_own_processes() {
    use bench_config::definition::{PeripheralDefinition, ProcessKind};
    let definition = example("hybrid_mill_extruder");
    let mounts: Vec<_> = definition.tools.iter().map(|mount| mount.mount_id.as_str()).collect();
    assert_eq!(mounts, ["spindle", "extruder"]);
    let kinds: Vec<_> = definition.processes.iter().map(|row| row.process).collect();
    assert_eq!(kinds, [ProcessKind::Milling, ProcessKind::Extrusion]);
    assert!(definition.peripherals.iter().any(|row| matches!(row, PeripheralDefinition::Extruder(_))));
    assert!(definition.peripherals.iter().any(|row| matches!(row, PeripheralDefinition::Spindle(_))));
}

#[test]
fn the_bed_slinger_moves_its_table_along_y() {
    let definition = example("bed_slinger_printer");
    let table = definition.tree.links.iter().find(|link| link.link_id.as_str() == "table").unwrap();
    let joint = definition.tree.joints.iter().find(|joint| Some(&joint.joint_id) == table.parent_joint.as_ref());
    assert!(joint.is_some_and(|joint| matches!(joint.kind, bench_config::definition::JointKind::Prismatic)));
}

#[test]
fn the_drag_knife_is_drawn_and_reported_as_unsimulated() {
    let catalogue = Catalogue::built_in().unwrap();
    let preset = bench_design::golden_designs(&catalogue).into_iter().find(|row| row.id == "drag_knife_cutter").unwrap();
    let result = evaluate(&preset.request, &catalogue);
    assert!(result.ready);
    assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_TOOL_UNSIMULATED"));
    assert!(result.definition_preview.unwrap().tools.is_empty());
}

#[test]
fn corexy_with_two_extruders_couples_its_belts_and_numbers_both_tools() {
    use bench_config::definition::{ActuatorRole, KinematicsDefinition, PeripheralDefinition};
    let definition = example("corexy_two_extruders");
    assert!(matches!(definition.kinematics, KinematicsDefinition::LinearMatrix(_)));
    assert!(matches!(definition.actuators[0].role, ActuatorRole::Coupled { solver_input: 0 }));
    assert!(matches!(definition.actuators[1].role, ActuatorRole::Coupled { solver_input: 1 }));
    let extruder_actuators: Vec<_> = definition
        .peripherals
        .iter()
        .filter_map(|row| if let PeripheralDefinition::Extruder(extruder) = row { Some(extruder.actuator.0) } else { None })
        .collect();
    assert_eq!(extruder_actuators, [3, 4]);
}

#[test]
fn the_scara_example_couples_three_actuators_and_warns_about_its_assumptions() {
    use bench_config::definition::{ActuatorRole, KinematicsDefinition};
    let catalogue = Catalogue::built_in().unwrap();
    let preset = bench_design::golden_designs(&catalogue).into_iter().find(|row| row.id == "morgan_scara_plotter").unwrap();
    let evaluation = evaluate(&preset.request, &catalogue);
    assert!(evaluation.ready, "{:?}", evaluation.findings);
    assert!(evaluation.findings.iter().any(|row| row.finding.code == "WIZ_SCARA_ASSUMPTIONS"));
    let definition = evaluation.definition_preview.unwrap();
    assert!(matches!(definition.kinematics, KinematicsDefinition::Scara(_)));
    assert!(definition.actuators.iter().take(3).all(|row| matches!(row.role, ActuatorRole::Coupled { .. })));
}

#[test]
fn the_trunnion_example_has_a_and_c_axes_on_actuators_three_and_five() {
    use bench_config::definition::{ActuatorRole, KinematicsDefinition};
    let definition = example("five_axis_trunnion_mill");
    assert!(matches!(definition.kinematics, KinematicsDefinition::FiveAxis(_)));
    let letters: Vec<char> = definition.axes.iter().map(|axis| axis.axis_id.0).collect();
    assert_eq!(letters, ['x', 'y', 'z', 'a', 'c']);
    assert!(matches!(definition.actuators[5].role, ActuatorRole::Motion { .. }));
    assert!(definition.tree.links.iter().any(|link| link.link_id.as_str() == "c_table"));
}

#[test]
fn every_ready_example_is_valid_and_checker_clean() {
    use bench_config::check::{check_compatibility, BoardInputs, ConfigInput};
    use bench_config::smoothie::{generate_config, ConfigDocument};
    let catalogue = Catalogue::built_in().unwrap();
    for preset in bench_design::golden_designs(&catalogue) {
        let result = evaluate(&preset.request, &catalogue);
        if !result.ready {
            continue;
        }
        let definition = result.definition_preview.unwrap();
        assert!(bench_config::validate(&definition, &[]).is_empty(), "{}", preset.id);
        let board = bench_types::BoardId::from_index(0);
        let generated = ConfigDocument::parse_str(&generate_config(&definition, &board).unwrap());
        let report = check_compatibility(
            &definition,
            &[BoardInputs {
                board_id: &board,
                config: ConfigInput::Present(&generated),
                card_empty: false,
                simulation: None,
                config_override: None,
                declared: None,
                booted_hashes: None,
            }],
        );
        assert_eq!(report.summary.errors, 0, "{}: {:#?}", preset.id, report.findings);
    }
}

#[test]
fn the_new_examples_are_ready() {
    let catalogue = Catalogue::built_in().unwrap();
    for id in ["morgan_scara_plotter", "five_axis_trunnion_mill"] {
        let preset = bench_design::golden_designs(&catalogue).into_iter().find(|row| row.id == id).unwrap();
        let result = evaluate(&preset.request, &catalogue);
        assert!(result.ready, "{id}: {:#?}", result.findings);
    }
}

#[test]
fn the_rack_router_writes_a_changer_with_slot_rows_and_a_tool_changing_process() {
    use bench_config::definition::{PeripheralDefinition, ProcessKind, ToolChangerKind};
    let definition = example("atc_rack_router");
    let changer = definition
        .peripherals
        .iter()
        .find_map(|row| if let PeripheralDefinition::ToolChanger(changer) = row { Some(changer) } else { None })
        .unwrap();
    assert_eq!(changer.kind, ToolChangerKind::RackLinear);
    assert_eq!(changer.spindle, "spindle");
    assert_eq!(changer.slots.len(), 6);
    assert!(!changer.slots[0].occupied);
    assert!(changer.slots.iter().any(|slot| slot.occupied));
    assert!(changer.slots.iter().all(|slot| slot.occupied == slot.tool_id.is_some()));
    assert!(definition.processes.iter().any(|row| row.process == ProcessKind::ToolChanging));
}

#[test]
fn the_carousel_mill_places_its_stations_on_a_circle() {
    use bench_config::definition::{PeripheralDefinition, ToolChangerKind};
    let definition = example("carousel_column_mill");
    let changer = definition
        .peripherals
        .iter()
        .find_map(|row| if let PeripheralDefinition::ToolChanger(changer) = row { Some(changer) } else { None })
        .unwrap();
    assert_eq!(changer.kind, ToolChangerKind::Carousel);
    assert_eq!(changer.slots.len(), 8);
}

#[test]
fn a_changer_without_the_drawbar_spindle_is_blocked() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut preset = bench_design::golden_designs(&catalogue).into_iter().find(|row| row.id == "atc_rack_router").unwrap();
    preset.request.design.tools[0].catalogue_id = "spindle_water_cooled".into();
    let result = evaluate(&preset.request, &catalogue);
    assert!(!result.ready);
    assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_CHANGER_SPINDLE"));
}
