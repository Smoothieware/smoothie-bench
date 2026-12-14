//! Guided router output through the ordinary machine schema and board compatibility checker.
#![allow(clippy::float_cmp)] // generated dimensions are asserted exactly: generation is deterministic
use bench_config::check::{check_compatibility, BoardInputs, ConfigInput};
use bench_config::definition::design::{
    AccessoryPlacement, Acknowledgement, AxisDesign, ComponentChoice, DeltaHeadLinkage, DesignParamValue,
    FrameClass,    EndstopChoice, PlateShape, PlateSide, ToolPlacement,
};
use bench_config::definition::{
    Attachment, HomeDirection, JointKind, JointValueSource, ProbeKind, ProbeTip, Shape, Transform,
};
use bench_config::smoothie::{generate_config, ConfigDocument};
use bench_config::{parse_definition, to_toml, validate};
use bench_design::{
    evaluate_design, infer_design, preserve_expert_edits, propose_axis, propose_layout, review_expert_edits,
    router_preset, Catalogue, CatalogueCategory, CatalogueMapping, CatalogueSupport, DesignAxisRequest, DesignEvaluation,
    DesignRequest,
};
use bench_types::{BoardId, MachineId};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
#[path = "router_generation/heads.rs"]
mod heads;
#[path = "router_generation/part.rs"]
mod part;

fn evaluate(request: &DesignRequest, catalogue: &Catalogue) -> DesignEvaluation {
    evaluate_design(request, MachineId::new("guided_router"), catalogue)
}

fn with_touch_probe(request: &mut DesignRequest) {
    let mut probe = request.design.tools[0].clone();
    probe.tool_instance_id = "touch_probe".into();
    probe.catalogue_id = "probe_touch_3d".into();
    request.design.tools.push(probe);
    request.design.heads[0].placements = [("spindle", -28.0), ("touch_probe", 38.0)]
        .into_iter()
        .map(|(id, u)| ToolPlacement {
            tool_instance_id: id.into(),
            position_mm: [u, 50.0],
            rotation_deg: 0.0,
            side: PlateSide::Front,
        })
        .collect();
}

#[test]
fn expert_review_restores_only_the_selected_generated_field() {
    let catalogue = Catalogue::built_in().unwrap();
    let request = router_preset(&catalogue);
    let generated = evaluate(&request, &catalogue).definition_preview.unwrap();
    let mut saved = generated.clone();
    saved.description = "Keep the expert description".into();
    saved.axes[0].max_speed = 23.0;
    let (preserved, review) = review_expert_edits(&saved, generated.clone(), &[]).unwrap();
    assert_eq!(preserved.axes[0].max_speed, 23.0);
    let choice = review.iter().find(|row| row.path.ends_with("/max_speed")).unwrap();
    assert!(choice.can_use_wizard);
    assert!(choice.path.contains("@axis_id"));
    let outside = review.iter().find(|row| row.path == "/description").unwrap();
    assert!(!outside.can_use_wizard);
    let restored =
        review_expert_edits(&saved, generated.clone(), &[choice.path.clone(), outside.path.clone()])
            .unwrap()
            .0;
    assert_eq!(restored.axes[0].max_speed, generated.axes[0].max_speed);
    assert_eq!(restored.description, saved.description);
}

#[test]
fn named_attachments_merge_independently_and_deleted_items_stay_deleted() {
    let catalogue = Catalogue::built_in().unwrap();
    let base = router_preset(&catalogue);
    let mut request = base.clone();
    with_touch_probe(&mut request);
    let generated = evaluate(&request, &catalogue).definition_preview.unwrap();
    let mut saved = generated.clone();
    let head = saved
        .tree
        .links
        .iter_mut()
        .find(|link| {
            link.attachments.iter().any(|attachment| matches!(attachment, Attachment::ProbeTip { .. }))
        })
        .unwrap();
    head.attachments.retain(|attachment| !matches!(attachment, Attachment::ProbeTip { .. }));
    head.attachments
        .insert(0, Attachment::Marker { name: "expert/~reference".into(), offset: Transform::default() });
    saved.axes.swap(0, 1);
    saved.axes[1].max_speed = 23.0;
    let (preserved, rows) = review_expert_edits(&saved, generated.clone(), &[]).unwrap();
    assert_eq!(preserved.tree, saved.tree);
    assert_eq!(preserved.axes, saved.axes);
    let deletion = rows.iter().find(|row| row.path.contains("@probe_tip.probe_id=")).unwrap();
    assert!(deletion.can_use_wizard);
    assert!(deletion.saved_value.is_none());
    assert!(deletion.wizard_value.is_some());
    assert!(rows.iter().any(|row| row.path.contains("expert~1~0reference") && !row.can_use_wizard));
    let restored =
        review_expert_edits(&saved, generated.clone(), std::slice::from_ref(&deletion.path)).unwrap().0;
    assert!(restored
        .tree
        .links
        .iter()
        .flat_map(|link| &link.attachments)
        .any(|attachment| matches!(attachment, Attachment::ProbeTip { .. })));
    assert_eq!(restored.axes[1].max_speed, 23.0);

    let without_probe = evaluate(&base, &catalogue).definition_preview.unwrap();
    let without_probe = preserve_expert_edits(&preserved, without_probe).unwrap();
    let returned = preserve_expert_edits(&without_probe, generated).unwrap();
    assert!(!returned
        .tree
        .links
        .iter()
        .flat_map(|link| &link.attachments)
        .any(|attachment| matches!(attachment, Attachment::ProbeTip { .. })));
}

#[test]
fn variant_change_and_identical_actuator_indexes_on_different_boards_are_independent() {
    let catalogue = Catalogue::built_in().unwrap();
    let generated = evaluate(&router_preset(&catalogue), &catalogue).definition_preview.unwrap();
    let mut saved = generated.clone();
    let mut extra_actuator = saved.actuators[0].clone();
    extra_actuator.board = Some(BoardId::from_index(1));
    saved.actuators.push(extra_actuator.clone());
    let moving_joint = saved
        .tree
        .joints
        .iter()
        .position(|joint| matches!(joint.value_source, JointValueSource::Axis { .. }))
        .unwrap();
    saved.tree.joints[moving_joint].value_source = JointValueSource::Constant { value: 4.0 };
    let (preserved, rows) = review_expert_edits(&saved, generated.clone(), &[]).unwrap();
    assert_eq!(preserved.tree.joints[moving_joint], saved.tree.joints[moving_joint]);
    let value_source = rows.iter().find(|row| row.path.ends_with("/value_source")).unwrap();
    assert!(value_source.can_use_wizard);
    assert!(rows.iter().any(|row| row.path.contains("@board=") && !row.can_use_wizard));
    let restored =
        review_expert_edits(&saved, generated.clone(), std::slice::from_ref(&value_source.path)).unwrap().0;
    assert_eq!(restored.tree.joints[moving_joint], generated.tree.joints[moving_joint]);
    assert!(restored.actuators.contains(&extra_actuator));
}

#[test]
fn generated_router_is_deterministic_valid_and_checker_clean() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    for travel in [200.0, 481.25, 1300.0] {
        request
            .design
            .architecture
            .as_mut()
            .unwrap()
            .params
            .insert("travel_x_mm".into(), DesignParamValue::Number(travel));
        let result = evaluate(&request, &catalogue);
        assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
        assert!(result.findings.is_empty(), "{:#?}", result.findings);
        let definition = result.definition_preview.unwrap();
        assert!(validate(&definition, &[]).is_empty());
        let documented = to_toml(&definition).unwrap();
        assert_eq!(parse_definition(&documented).unwrap(), definition);
        assert_eq!(to_toml(&evaluate(&request, &catalogue).definition_preview.unwrap()).unwrap(), documented);
        assert_eq!(definition.axes[0].max, travel);
        assert_eq!(definition.tree.links[0].link_id.as_str(), "frame");
        assert_eq!(definition.tree.links[1].link_id.as_str(), "table");

        let board_id = BoardId::from_index(0);
        let generated = ConfigDocument::parse_str(&generate_config(&definition, &board_id).unwrap());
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
        assert_eq!(report.summary.errors, 0, "{:#?}", report.findings);
        assert_eq!(report.summary.warnings, 0, "{:#?}", report.findings);
    }
}

#[test]
fn fixed_bridge_mill_moves_the_part_and_configures_a_distinct_spherical_probe() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.architecture.as_mut().unwrap().catalogue_id = "fixed_gantry_moving_table".into();
    with_touch_probe(&mut request);
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert_eq!(definition.axes[1].max, 260.0);
    let joint = |link: &str| {
        let link = definition.tree.links.iter().find(|row| row.link_id.as_str() == link).unwrap();
        definition
            .tree
            .joints
            .iter()
            .find(|joint| Some(&joint.joint_id) == link.parent_joint.as_ref())
            .unwrap()
    };
    assert_eq!(joint("gantry").kind, JointKind::Fixed);
    assert_eq!(joint("table").axis_in_parent, [0.0, -1.0, 0.0]);
    assert!(matches!(joint("table").value_source, JointValueSource::Axis { axis } if axis.0 == 'y'));
    assert_eq!(definition.peripherals.len(), 1);
    assert_eq!(definition.probes.len(), 1);
    assert_eq!(definition.probes[0].tip, ProbeTip::Sphere { radius: 2.5 });
    let tip =
        definition.tree.links.last().unwrap().attachments.iter().find_map(|attachment| match attachment {
            Attachment::ProbeTip { offset, .. } => Some(offset.translation),
            _ => None,
        });
    assert_eq!(tip, Some([38.0, 50.0, -9.0]));
    let id = BoardId::from_index(0);
    let generated = ConfigDocument::parse_str(&generate_config(&definition, &id).unwrap());
    let report = check_compatibility(
        &definition,
        &[BoardInputs {
            board_id: &id,
            config: ConfigInput::Present(&generated),
            card_empty: false,
            simulation: None,
            config_override: None,
            declared: None,
            booted_hashes: None,
        }],
    );
    assert_eq!(report.summary.errors, 0, "{:#?}", report.findings);
    assert_eq!(report.summary.warnings, 0, "{:#?}", report.findings);
    let mut expert = definition.clone();
    expert.design = None;
    let inferred = infer_design(&expert, &catalogue);
    let inferred_architecture = inferred.request.design.architecture.unwrap();
    assert_eq!(inferred_architecture.catalogue_id, "fixed_gantry_moving_table");
    assert_eq!(inferred_architecture.params["travel_y_mm"], DesignParamValue::Number(260.0));
    assert!(inferred.unknowns.iter().any(|message| message.contains("tolerance")));
    assert_eq!(inferred.request.design.tools.len(), 1);
}

#[test]
fn partial_design_draws_and_an_unsupported_architecture_does_not_generate() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let architecture = request.design.architecture.take().unwrap();
    let partial = evaluate(&request, &catalogue);
    assert!(!partial.ready && partial.definition_preview.is_none());
    assert!(partial.kinematic_tree.links[1].visual.len() > 1);
    request.design.architecture = Some(architecture);
    request.design.architecture.as_mut().unwrap().catalogue_id = "horizontal_mill".into();
    let unsupported = evaluate(&request, &catalogue);
    assert!(!unsupported.ready && unsupported.definition_preview.is_none());
    assert!(unsupported.findings.iter().any(|finding| finding.finding.code == "WIZ_ARCHITECTURE_GENERATOR"));
}

#[test]
fn large_partial_design_keeps_preview_evaluation_under_the_interactive_budget() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let spindle = request.design.tools[0].clone();
    request.design.tools = (0..8)
        .map(|index| bench_config::definition::design::ToolChoice {
            tool_instance_id: format!("spindle_{index}"),
            ..spindle.clone()
        })
        .collect();
    request.design.heads[0].placements.clear();
    request.design.heads[0].heights.clear();
    let component =
        |catalogue_id: &str| ComponentChoice { catalogue_id: catalogue_id.into(), params: BTreeMap::new() };
    request.design.axes = ["x", "y", "z", "a", "b", "c"]
        .into_iter()
        .map(|axis| AxisDesign {
            axis_group: axis.into(),
            drive: component("ball_screw"),
            guide: component("profile_rail_hgr"),
            motor: component("stepper_nema_23"),
            motor_count: 1,
            reduction: 1.0,
            microsteps: 16,
            travel_mm: 100.0,
            endstop_min: EndstopChoice::Mechanical,
            endstop_max: EndstopChoice::None,
            homing: HomeDirection::Min,
            brake: false,
            counterbalance: None,
            encoder: false,
        })
        .collect();
    request.design.accessories = (0..40)
        .map(|index| AccessoryPlacement {
            instance_id: format!("mount_{index}"),
            catalogue_id: "vacuum_table".into(),
            parent_link: "table".into(),
            transform: Transform::default(),
            params: BTreeMap::new(),
        })
        .collect();

    let start = Instant::now();
    let result = evaluate(&request, &catalogue);
    let elapsed = start.elapsed();
    eprintln!("Large partial design evaluated in {elapsed:?}");
    // Eight head tools are a legal head now; the unsupported a, b and c axis groups keep the design unready.
    assert!(!result.ready);
    assert!(result.findings.iter().any(|finding| finding.finding.code == "WIZ_AXIS_UNSUPPORTED"));
    assert!(elapsed < Duration::from_millis(100), "Evaluation took {elapsed:?}");
}

#[test]
fn eight_tool_head_with_default_axes_evaluates_under_the_interactive_budget() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let spindle = request.design.tools[0].clone();
    request.design.tools = (0..8)
        .map(|index| bench_config::definition::design::ToolChoice {
            tool_instance_id: format!("spindle_{index}"),
            catalogue_id: if index < 3 { "fdm_direct_drive" } else { "spindle_water_cooled" }.into(),
            ..spindle.clone()
        })
        .collect();
    request.design.heads[0].placements.clear();
    request.design.heads[0].heights.clear();
    let start = Instant::now();
    let result = evaluate(&request, &catalogue);
    let elapsed = start.elapsed();
    eprintln!("Eight-tool head evaluated in {elapsed:?}");
    assert!(result.definition_preview.is_some());
    assert!(elapsed < Duration::from_millis(100), "Evaluation took {elapsed:?}");
}

#[test]
fn axis_comparison_preserves_travel_and_matches_generated_pulse_calibration() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut args = DesignAxisRequest { request: router_preset(&catalogue), axis_group: "z".into() };
    let ranking = propose_axis(&args, &catalogue).unwrap();
    let current = ranking.current.unwrap();
    assert_eq!(current.axis.homing, HomeDirection::Max);
    assert!((current.steps_per_mm - 800.0).abs() < 1e-10);
    let top = &ranking.options[0];
    assert!(top.meets_resolution);
    assert_eq!(top.axis.guide, current.axis.guide);
    assert_eq!(top.axis.homing, current.axis.homing);
    assert!((top.axis.travel_mm - current.axis.travel_mm).abs() < 1e-10);
    assert!(ranking.options.windows(2).all(|pair| { pair[0].meets_resolution || !pair[1].meets_resolution }));
    args.request.design.axes.push(top.axis.clone());
    let generated = evaluate(&args.request, &catalogue);
    assert!(generated.ready, "{:#?}", generated.findings);
    let limit = generated.definition_preview.unwrap();
    assert!((limit.actuators[2].steps_per_unit.unwrap() - top.steps_per_mm).abs() < 1e-10);
    args.axis_group = "a".into();
    assert!(propose_axis(&args, &catalogue).is_none());
}

#[test]
fn force_is_scoped_to_the_inputs_and_only_changes_the_finding_flags() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.purpose.tolerance_mm = 0.0005;
    let result = evaluate(&request, &catalogue);
    let finding = result.findings.iter().find(|row| row.finding.code == "WIZ_PULSE_RESOLUTION").unwrap();
    request.design.acknowledgements.push(Acknowledgement {
        finding_id: finding.finding.finding_id.clone(),
        code: finding.finding.code.into(),
        subject_hash: finding.subject_hash.clone().unwrap(),
        subject_inputs: finding.subject_inputs.clone(),
        forced_at: "2026-01-01T00:00:00Z".into(),
        note: None,
    });
    let axes = result.definition_preview.unwrap().axes;
    request.name = "Renamed".into();
    let changed = evaluate(&request, &catalogue);
    let finding_id = finding.finding.finding_id.clone();
    let finding = changed.findings.iter().find(|row| row.finding.finding_id == finding_id).unwrap();
    assert!(finding.finding.acknowledged);
    assert_eq!(axes, changed.definition_preview.unwrap().axes);
    for tolerance in [0.000_475, 0.000_524, 0.000_525] {
        request.design.purpose.tolerance_mm = tolerance;
        let changed = evaluate(&request, &catalogue);
        let matching = changed.findings.iter().find(|row| row.finding.finding_id == finding_id).unwrap();
        assert!(matching.finding.acknowledged, "{tolerance}");
        assert!(matching.acknowledgement_expiry_reason.is_none());
    }
    request.design.purpose.tolerance_mm = 0.000_526;
    let changed = evaluate(&request, &catalogue);
    let expired = changed.findings.iter().find(|row| row.finding.finding_id == finding_id).unwrap();
    assert!(expired.acknowledgement_expired && !expired.finding.acknowledged);
    assert!(expired.acknowledgement_expiry_reason.unwrap().contains("more than 5%"));

    request.design.purpose.tolerance_mm = 0.0005;
    let axis_request = DesignAxisRequest { request: request.clone(), axis_group: "x".into() };
    let current = propose_axis(&axis_request, &catalogue).unwrap().current.unwrap();
    let mut x = current.axis;
    let motor_id =
        if x.motor.catalogue_id == "stepper_nema_17" { "stepper_nema_23" } else { "stepper_nema_17" };
    x.motor.catalogue_id = motor_id.into();
    request.design.axes = vec![x];
    let changed = evaluate(&request, &catalogue);
    let expired = changed.findings.iter().find(|row| row.finding.finding_id == finding_id).unwrap();
    assert!(expired.acknowledgement_expired && !expired.finding.acknowledged);
    assert!(expired.acknowledgement_expiry_reason.unwrap().contains("A choice"));
}

#[test]
fn router_estimates_follow_the_moving_joint_and_leave_ratings_unknown() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.purpose.part_mass_kg = 10.0;
    let gantry = evaluate(&request, &catalogue);
    assert!(gantry.ready);
    let known_y = gantry
        .estimates
        .iter()
        .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some("y"))
        .unwrap();
    let capability = gantry.capability.as_ref().unwrap();
    // The router's default HGR20 guides add 4 × 0.30 kg of HIWIN carriage blocks for each of the three axes moving with Y.
    let expected = capability.gantry_beam_mass_kg.unwrap() + capability.spindle_mass_kg.unwrap() + 3.0 * 1.2;
    assert!((known_y.value.unwrap() - expected).abs() < 1e-9, "{:?} against {expected}", known_y.value);
    assert!(!known_y.inputs.iter().any(|input| input.contains("Declared part")));
    assert!(!known_y.sources.is_empty());

    request.design.architecture.as_mut().unwrap().catalogue_id = "fixed_gantry_moving_table".into();
    let table = evaluate(&request, &catalogue);
    assert!(table.ready);
    let get = |id: &str, axis: Option<&str>| {
        table.estimates.iter().find(|row| row.id == id && row.axis.as_deref() == axis).unwrap()
    };
    // 10 kg of part plus the 4 × 0.30 kg HGR20 carriage blocks of the Y axis; force is mass × 1 m/s².
    let table_mass = get("moving_mass_known", Some("y")).value.unwrap();
    assert!((table_mass - 11.2).abs() < 1e-9, "{table_mass}");
    let table_force = get("linear_force_known", Some("y")).value.unwrap();
    assert!((table_force - 11.2).abs() < 1e-9, "{table_force}");
    assert!(get("ideal_motor_torque_known", Some("y")).value.unwrap() > 0.0);
    assert!(get("motor_speed", Some("x")).value.unwrap() > 0.0);
    assert!(get("pulse_limit", Some("x")).margin.unwrap() >= 0.0);
    assert!(get("beam_load_at_tolerance", None).value.unwrap() > 0.0);
    assert!(!get("beam_load_at_tolerance", None).sources.is_empty());
    for id in ["process_force", "tool_deflection", "physical_speed", "drive_limits", "vertical_holding"] {
        let row = get(id, None);
        assert_eq!(row.value, None);
        assert!(row.unavailable_reason.is_some());
    }
}

#[test]
fn column_mill_moves_part_in_two_axes_and_warns_only_at_the_tipping_limit() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.architecture.as_mut().unwrap().catalogue_id = "c_frame_column_mill".into();
    request.design.purpose.part_size_mm = [8.0, 40.0, 100.0];
    request.design.purpose.part_mass_kg = 7.0;
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.as_ref().unwrap();
    for (name, axis, parent, direction) in [
        ("table", 'x', "saddle", [-1.0, 0.0, 0.0]),
        ("saddle", 'y', "frame", [0.0, -1.0, 0.0]),
        ("head", 'z', "column", [0.0, 0.0, 1.0]),
    ] {
        let link = definition.tree.links.iter().find(|row| row.link_id.as_str() == name).unwrap();
        let joint = definition
            .tree
            .joints
            .iter()
            .find(|row| Some(&row.joint_id) == link.parent_joint.as_ref())
            .unwrap();
        assert_eq!(joint.axis_in_parent, direction);
        assert_eq!(joint.parent_link.as_str(), parent);
        assert!(matches!(joint.value_source, JointValueSource::Axis { axis: id } if id.0 == axis));
    }
    let inferred = infer_design(definition, &catalogue).request.design.architecture.unwrap();
    assert_eq!(inferred.catalogue_id, "c_frame_column_mill");
    let finding = |evaluation: &DesignEvaluation| {
        evaluation.findings.iter().filter(|row| row.finding.code == "WIZ_PART_TIPPING").count()
    };
    assert_eq!(finding(&result), 1);
    assert!(result.charts.iter().all(|chart| !chart.id.starts_with("gantry_")), "column must not use a simply supported beam");
    assert!(result.capability.unwrap().gantry_beam_stiffness_n_per_mm.is_none());
    for axis in ["x", "y"] {
        let sum = result
            .estimates
            .iter()
            .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some(axis))
            .unwrap();
        // 7.0 kg of part and spindle plus 4 × 0.30 kg HGR20 carriage blocks per guide set that moves with the axis (the table sits on the Y guides, which ride the X ones).
        assert!((sum.value.unwrap() - if axis == "x" { 8.2 } else { 9.4 }).abs() < 1e-9, "{:?}", sum.value);
    }
    let tip = result
        .estimates
        .iter()
        .find(|row| row.id == "table_tipping_acceleration" && row.axis.as_deref() == Some("x"))
        .unwrap();
    assert!((tip.value.unwrap() - 784.532).abs() < 1e-8);
    assert!((tip.margin.unwrap() + 215.468).abs() < 1e-8);
    let board_id = BoardId::from_index(0);
    let config = ConfigDocument::parse_str(&generate_config(definition, &board_id).unwrap());
    let report = check_compatibility(
        definition,
        &[BoardInputs {
            board_id: &board_id,
            config: ConfigInput::Present(&config),
            simulation: None,
            card_empty: false,
            config_override: None,
            declared: None,
            booted_hashes: None,
        }],
    );
    assert_eq!(report.findings.iter().map(|row| row.code).collect::<Vec<_>>(), ["CFG_I001"]);

    request.design.purpose.part_size_mm[0] = 12.0;
    assert_eq!(finding(&evaluate(&request, &catalogue)), 0);
}

#[test]
fn the_chosen_starting_tool_is_mounted_and_an_unfit_one_blocks() {
    let catalogue = Catalogue::built_in().expect("catalogue");
    let mut request = router_preset(&catalogue);
    request.design.starting_tool = Some("endmill_3mm_2f".into());
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?}", result.findings);
    let definition = result.definition_preview.expect("definition");
    assert_eq!(
        definition.tools[0].default_tool.as_ref().map(bench_types::ToolId::as_str),
        Some("endmill_3mm_2f")
    );

    request.design.starting_tool = Some("no_such_cutter".into());
    let refused = evaluate(&request, &catalogue);
    assert!(!refused.ready);
    assert!(refused.findings.iter().any(|row| row.finding.code == "WIZ_STARTING_TOOL"));
}

#[test]
fn every_catalogue_accessory_is_wired_or_marked_as_drawn_only() {
    let catalogue = Catalogue::built_in().unwrap();
    let accessories = catalogue.view().entries.iter().filter(|entry| entry.category == CatalogueCategory::Accessory);
    for entry in accessories {
        let mut request = router_preset(&catalogue);
        request.design.accessories.push(AccessoryPlacement {
            instance_id: "extra_1".into(),
            catalogue_id: entry.id.clone(),
            params: BTreeMap::new(),
            transform: Transform::default(),
            parent_link: "frame".into(),
        });
        let result = evaluate(&request, &catalogue);
        let has = |code: &str| result.findings.iter().any(|row| row.finding.code == code);
        assert!(!has("WIZ_ACCESSORY_GENERATOR"), "{}", entry.id);
        let definition = result.definition_preview.as_ref().expect("preview");
        let wired = definition.peripherals.iter().any(|row| row.peripheral_id() == "extra_1");
        match entry.maps_to {
            CatalogueMapping::Fan | CatalogueMapping::Relay => assert!(wired && result.ready, "{}", entry.id),
            CatalogueMapping::Unmodelled | CatalogueMapping::Changer => {}
            _ => assert!(has("WIZ_ACCESSORY_VISUAL_ONLY") && result.ready, "{}", entry.id),
        }
    }
}

#[test]
fn relays_without_a_usual_gcode_each_get_their_own_command() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    for (instance_id, catalogue_id) in [("dust_1", "dust_collector"), ("ssr_1", "solid_state_relay")] {
        request.design.accessories.push(AccessoryPlacement {
            instance_id: instance_id.into(),
            catalogue_id: catalogue_id.into(),
            params: BTreeMap::new(),
            transform: Transform::default(),
            parent_link: "frame".into(),
        });
    }
    let definition = evaluate(&request, &catalogue).definition_preview.unwrap();
    let config = generate_config(&definition, &BoardId::from_index(0)).unwrap();
    for line in ["dust_1.input_on_command = M42.1", "ssr_1.input_off_command = M43.2"] {
        assert!(config.contains(line), "{line}\n{config}");
    }
}

#[test]
fn a_long_fast_ball_screw_axis_gets_a_critical_speed_chart_and_a_warning() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let choices = evaluate(&request, &catalogue).axis_choices;
    let mut x = choices.into_iter().find(|row| row.axis_group == "x").unwrap();
    x.drive.catalogue_id = "ball_screw".into();
    x.drive.params = BTreeMap::from([
        ("diameter_mm".into(), DesignParamValue::Number(12.0)),
        ("lead_mm".into(), DesignParamValue::Number(4.0)),
        ("unsupported_mm".into(), DesignParamValue::Number(3000.0)),
    ]);
    request.design.axes = vec![x];
    let result = evaluate(&request, &catalogue);
    let chart = result.charts.iter().find(|chart| chart.id == "screw_critical_speed_x").unwrap();
    assert_eq!(chart.operating_x, Some(3000.0));
    assert!(chart.series.windows(2).all(|pair| pair[1][1] < pair[0][1]), "longer screws are slower");
    assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_SCREW_CRITICAL_SPEED"));
}

#[test]
fn purpose_rules_fire_on_their_inputs_and_stay_quiet_otherwise() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let codes = |request: &DesignRequest| {
        evaluate(request, &catalogue).findings.into_iter().map(|row| row.finding.code).collect::<Vec<_>>()
    };
    let quiet = codes(&request);
    for code in ["WIZ_METAL_LIGHT_FRAME", "WIZ_SUPPORT_MISSING", "WIZ_ENCLOSURE_ADVISED"] {
        assert!(!quiet.contains(&code), "{code}");
    }
    request.design.purpose.materials = vec!["aluminium".into()];
    request.design.frame_class = Some(FrameClass::Light);
    request.design.accessories.push(AccessoryPlacement {
        instance_id: "vacuum_1".into(),
        catalogue_id: "vacuum_table".into(),
        params: BTreeMap::new(),
        transform: Transform::default(),
        parent_link: "table".into(),
    });
    let loud = codes(&request);
    for code in ["WIZ_METAL_LIGHT_FRAME", "WIZ_SUPPORT_MISSING"] {
        assert!(loud.contains(&code), "{code}");
    }
}

#[test]
fn every_catalogue_tool_without_a_simulation_model_can_be_added_as_a_drawn_one() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let drawn: Vec<_> = catalogue
        .view()
        .entries
        .iter()
        .filter(|entry| entry.category == CatalogueCategory::Tool)
        .filter(|entry| {
            entry.maps_to == CatalogueMapping::Unmodelled
                || (entry.support == CatalogueSupport::VisualOnly
                    && entry.id != "pen_servo_lift"
                    && !matches!(
                        entry.maps_to,
                        CatalogueMapping::Spindle | CatalogueMapping::Laser | CatalogueMapping::Extruder
                    ))
        })
        .map(|entry| entry.id.clone())
        .collect();
    assert!(drawn.len() > 30);
    for id in drawn {
        request.design.tools[0].catalogue_id.clone_from(&id);
        request.design.tools[0].params.clear();
        let result = evaluate(&request, &catalogue);
        assert!(result.ready, "{id}: {:#?} {:#?}", result.findings, result.definition_findings);
        assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_TOOL_UNSIMULATED"), "{id}");
    }
}

#[test]
fn every_gripper_and_pick_and_place_nozzle_can_be_added_as_a_drawn_one() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let grippers: Vec<_> = catalogue
        .view()
        .entries
        .iter()
        .filter(|entry| entry.category == CatalogueCategory::Tool && entry.maps_to == CatalogueMapping::Gripper)
        .map(|entry| entry.id.clone())
        .collect();
    assert!(grippers.len() >= 6, "{grippers:?}");
    let grippers: Vec<_> = grippers.into_iter().chain(["drill_unit".to_string()]).collect();
    for id in grippers {
        request.design.tools[0].catalogue_id.clone_from(&id);
        request.design.tools[0].params.clear();
        let result = evaluate(&request, &catalogue);
        assert!(result.ready, "{id}: {:#?} {:#?}", result.findings, result.definition_findings);
        assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_TOOL_UNSIMULATED"), "{id}");
    }
}

#[test]
fn an_inductive_probe_becomes_an_inductive_probe_with_its_catalogue_standoff() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    with_touch_probe(&mut request);
    request.design.tools[1].catalogue_id = "probe_inductive".into();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert_eq!(definition.probes.len(), 1);
    assert_eq!(definition.probes[0].kind, ProbeKind::Inductive { threshold_mm: 4.0 });
    assert!(definition.inputs.iter().any(|input| input.input_id.as_str() == "touch_probe_trigger"));
}

#[test]
fn a_capacitive_probe_senses_any_material_within_its_catalogue_standoff() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    with_touch_probe(&mut request);
    request.design.tools[1].catalogue_id = "probe_capacitive".into();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert_eq!(definition.probes[0].kind, ProbeKind::Optical { threshold_mm: 5.0 });
}

#[test]
fn a_dockable_switch_probe_and_a_nozzle_contact_probe_are_mechanical_probes() {
    let catalogue = Catalogue::built_in().unwrap();
    for id in ["probe_klicky_dockable", "probe_nozzle_contact_loadcell", "probe_spindle_inserted"] {
        let mut request = router_preset(&catalogue);
        with_touch_probe(&mut request);
        request.design.tools[1].catalogue_id = id.into();
        let result = evaluate(&request, &catalogue);
        assert!(result.ready, "{id}: {:#?} {:#?}", result.findings, result.definition_findings);
        let definition = result.definition_preview.unwrap();
        assert_eq!(definition.probes.len(), 1, "{id}");
        assert_eq!(definition.probes[0].kind, ProbeKind::Mechanical, "{id}");
    }
}

#[test]
fn a_bltouch_gets_a_trigger_input_and_a_deploy_output() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    with_touch_probe(&mut request);
    request.design.tools[1].catalogue_id = "probe_bltouch_servo".into();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert_eq!(definition.probes.len(), 1);
    let deploy = definition.probes[0].deploy_pin.clone().expect("deploy pin");
    assert!(definition.inputs.iter().all(|input| input.pin != deploy));
}

#[test]
fn a_requested_trim_cuts_a_rectangular_plate_around_its_tools_and_keeps_the_mount_band() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    with_touch_probe(&mut request);
    let PlateShape::Rectangle { width, depth } = request.design.heads[0].plate.shape else {
        panic!("the router preset has a rectangular plate");
    };
    let area = |points: &[[f64; 2]]| {
        points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
    };
    let full = evaluate(&request, &catalogue).plate_outlines[0].clone();
    assert!(!full.trimmed);
    request.design.heads[0].plate.auto_trim = true;
    let result = evaluate(&request, &catalogue);
    let trimmed = &result.plate_outlines[0];
    assert!(trimmed.trimmed, "{:#?}", result.findings);
    assert!(result.findings.iter().all(|row| row.finding.code != "WIZ_PLATE_TRIM_UNAVAILABLE"));
    assert!(area(&trimmed.perimeter_mm) > 0.0, "the outline runs counter-clockwise");
    assert!(area(&trimmed.perimeter_mm) < width * depth, "material was removed");
    assert!(trimmed.perimeter_mm.iter().all(|[x, y]| x.abs() <= width / 2.0 + 1e-9 && *y >= 0.0 && *y <= depth + 1e-9));
    assert!(trimmed.perimeter_mm.contains(&[-width / 2.0, 0.0]) && trimmed.perimeter_mm.contains(&[width / 2.0, 0.0]));
    assert!(
        result.findings.iter().all(|row| row.finding.code != "WIZ_PLATE_OVERHANG"),
        "every footprint stays on the trimmed plate: {:#?}",
        result.findings
    );
}

#[test]
fn a_head_camera_becomes_a_camera_that_follows_the_head() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let id = "camera_downward";
    request.design.tools[0].catalogue_id = id.into();
    request.design.tools[0].params.clear();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{id}: {:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    let tool_id = &request.design.tools[0].tool_instance_id;
    assert!(definition.cameras.iter().any(|camera| camera.id.as_str() == tool_id), "{id}");
}

#[test]
fn a_side_nozzle_camera_looks_at_the_tool_tip_instead_of_straight_down() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    with_touch_probe(&mut request);
    request.design.tools[1].catalogue_id = "camera_side_nozzle".into();
    request.design.tools[1].params.clear();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    assert!(result.findings.iter().all(|row| row.finding.code != "WIZ_TOOL_UNSIMULATED"));
    let definition = result.definition_preview.unwrap();
    let tool_id = &request.design.tools[1].tool_instance_id;
    let camera = definition.cameras.iter().find(|camera| camera.id.as_str() == tool_id).expect("camera");
    let text = serde_json::to_string(&camera.mount).unwrap();
    assert!(!text.contains("\"rotation_deg\":[0.0,0.0,0.0]"), "tilted towards the tool: {text}");
}

#[test]
fn a_sourced_guide_carriage_mass_joins_the_moving_mass_of_its_axis() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let before = evaluate(&request, &catalogue);
    request.design.axes = before.axis_choices.clone();
    assert_eq!(request.design.axes.len(), 3);
    for axis in &mut request.design.axes {
        axis.guide.catalogue_id = "linear_rail_mgn".into();
        axis.guide.params.clear();
    }
    let after = evaluate(&request, &catalogue);
    let known = |result: &DesignEvaluation, axis: &str| {
        result
            .estimates
            .iter()
            .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some(axis))
            .unwrap()
            .clone()
    };
    // The default MGN12 has 2 rails with 2 blocks each, 0.030 kg per HIWIN MGN12C block: 0.12 kg per axis.
    // Only the Z blocks ride on the head, so Z gains exactly one set.
    let (old_z, new_z) = (known(&before, "z"), known(&after, "z"));
    let codes: Vec<_> = after.findings.iter().map(|row| row.finding.finding_id.clone()).collect();
    // The router starts on HGR20 guides (4 × 0.300 kg of blocks); the lighter MGN12 blocks replace them (4 × 0.030 kg).
    let added = new_z.value.unwrap() - old_z.value.unwrap_or(0.0);
    assert!(
        (added - (0.12 - 1.2)).abs() < 1e-9,
        "z added {added} kg; ready {}; findings {codes:?}; inputs {:?}",
        after.ready,
        new_z.inputs
    );
    assert!(old_z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.300 kg)")), "{:?}", old_z.inputs);
    assert!(new_z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.030 kg)")));
    // The head rides the X carriage, so X lists its own blocks and the Z blocks too.
    let new_x = known(&after, "x");
    assert!(new_x.inputs.iter().any(|input| input.contains("X guide carriage blocks (4 × 0.030 kg)")), "{:?}", new_x.inputs);
    let new = new_z;
    assert!(new.sources.iter().any(|source| source.contains("table 3.79")));
}

#[test]
fn every_axis_with_a_known_moving_mass_gets_a_mass_by_part_chart() {
    let catalogue = Catalogue::built_in().unwrap();
    let request = router_preset(&catalogue);
    let result = evaluate(&request, &catalogue);
    let chart = result
        .charts
        .iter()
        .find(|chart| chart.id == "moving_mass_parts_z")
        .expect("the Z axis carries the spindle, a part of known mass");
    assert_eq!(chart.y_unit, "kg");
    assert!(chart.series.iter().all(|point| point[1] > 0.0), "{:?}", chart.series);
    assert!(chart.label.contains("no known mass"), "{}", chart.label);
    assert_eq!(chart.point_labels.len(), chart.series.len());
    let sum: f64 = chart.series.iter().map(|point| point[1]).sum();
    let known = result
        .estimates
        .iter()
        .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some("z"))
        .and_then(|row| row.value)
        .unwrap();
    assert!((sum - known).abs() < 1e-9, "chart {sum} kg against estimate {known} kg");
}

#[test]
fn heavy_profile_rail_blocks_use_the_sourced_hiwin_weight_of_their_size() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let before = evaluate(&request, &catalogue);
    request.design.axes = before.axis_choices.clone();
    for axis in &mut request.design.axes {
        axis.guide.catalogue_id = "profile_rail_hgr".into();
        axis.guide.params.clear();
    }
    let after = evaluate(&request, &catalogue);
    let z = after
        .estimates
        .iter()
        .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some("z"))
        .unwrap();
    // The default HGR20 has 2 rails with 2 blocks each, 0.30 kg per HGH20CA block.
    assert!(
        z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.300 kg)")),
        "inputs {:?}",
        z.inputs
    );
    assert!(z.sources.iter().any(|source| source.contains("GW-11-6-EN-2302-K")), "{:?}", z.sources);
}

#[test]
fn a_motor_that_cannot_hold_the_known_load_is_flagged_and_a_strong_one_is_not() {
    let catalogue = Catalogue::built_in().unwrap();
    let request = router_preset(&catalogue);
    let normal = evaluate(&request, &catalogue);
    let torque_rows: Vec<_> =
        normal.estimates.iter().filter(|row| row.id == "ideal_motor_torque_known").collect();
    assert!(torque_rows.iter().all(|row| row.margin.is_some_and(|margin| margin > 0.0)), "{torque_rows:?}");
    assert!(torque_rows.iter().all(|row| row.sources.iter().any(|source| source.contains("PKP266D28M2"))));
    assert!(normal.findings.iter().all(|row| row.finding.code != "WIZ_MOTOR_TORQUE_LOW"));

    // A 5 000 kg part cannot be held by a NEMA 23 on the default screw drive.
    // The part only loads the drives when the table moves, so use the moving-table architecture.
    let mut heavy = request.clone();
    heavy.design.purpose.part_mass_kg = 5000.0;
    heavy.design.architecture.as_mut().unwrap().catalogue_id = "fixed_gantry_moving_table".into();
    let result = evaluate(&heavy, &catalogue);
    assert!(
        result.findings.iter().any(|row| row.finding.code == "WIZ_MOTOR_TORQUE_LOW"),
        "{:?}",
        result.estimates.iter().filter(|row| row.id == "ideal_motor_torque_known").map(|row| (&row.axis, row.value, row.margin)).collect::<Vec<_>>()
    );
}
