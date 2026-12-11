//! Part of `router_generation`: beam load, tool heads and accessories.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
fn allowable_beam_load_uses_current_tolerance_and_span() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    request.design.purpose.tolerance_mm = 0.03;
    let result = evaluate(&request, &catalogue);
    let stiffness = result.charts.iter().find(|chart| chart.id == "gantry_beam_stiffness").unwrap();
    let load = result.charts.iter().find(|chart| chart.id == "gantry_beam_tolerance_load").unwrap();
    assert_eq!(load.series.len(), stiffness.series.len());
    for ([span, target], [same_span, k]) in load.series.iter().zip(&stiffness.series) {
        assert!((span - same_span).abs() < 1e-9);
        assert!((target - 0.03 * k).abs() < 1e-9);
    }
    assert!(load.series.windows(2).all(|pair| pair[0][1] > pair[1][1]));
    let estimate = result.estimates.iter().find(|row| row.id == "beam_load_at_tolerance").unwrap();
    assert!((load.series[5][1] - estimate.value.unwrap()).abs() < 1e-9);
}

#[test]
fn laser_head_replaces_the_spindle_and_the_generated_config_is_checker_clean() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let tool = &mut request.design.tools[0];
    tool.catalogue_id = "laser_diode".into();
    tool.params.clear();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert!(validate(&definition, &[]).is_empty());
    assert!(matches!(
        definition.peripherals.as_slice(),
        [bench_config::definition::PeripheralDefinition::Laser(laser)] if laser.max_power_w > 0.0
    ));
    assert!(definition
        .processes
        .iter()
        .any(|row| row.process == bench_config::definition::ProcessKind::Laser));
    assert!(definition.tools[0].accepts == [bench_config::definition::ToolKind::Laser]);
    assert_eq!(
        to_toml(&evaluate(&request, &catalogue).definition_preview.unwrap()).unwrap(),
        to_toml(&definition).unwrap()
    );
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
}

#[test]
fn extruder_head_writes_a_heater_thermistor_extruder_motor_and_fdm_process() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let tool = &mut request.design.tools[0];
    tool.catalogue_id = "fdm_direct_drive".into();
    tool.params.clear();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert!(validate(&definition, &[]).is_empty());
    use bench_config::definition::PeripheralDefinition as P;
    assert!(definition.peripherals.iter().any(|row| matches!(row, P::Extruder(_))));
    assert!(definition.peripherals.iter().any(|row| matches!(row, P::Heater(_))));
    assert_eq!(definition.actuators.len(), 4);
    assert!(definition
        .processes
        .iter()
        .any(|row| row.process == bench_config::definition::ProcessKind::Extrusion));
    assert_eq!(
        to_toml(&evaluate(&request, &catalogue).definition_preview.unwrap()).unwrap(),
        to_toml(&definition).unwrap()
    );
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
}

#[test]
fn shape_only_accessories_are_drawn_on_their_link_and_unknown_links_block() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let before = evaluate(&request, &catalogue).definition_preview.unwrap();
    let frame_visuals = before.tree.links[0].visual.len();
    request.design.accessories.push(AccessoryPlacement {
        instance_id: "filter_1".into(),
        catalogue_id: "air_filter".into(),
        parent_link: "frame".into(),
        transform: bench_config::definition::Transform::default(),
        params: BTreeMap::new(),
    });
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    assert!(definition.tree.links[0].visual.len() > frame_visuals);
    request.design.accessories[0].parent_link = "nowhere".into();
    let result = evaluate(&request, &catalogue);
    assert!(!result.ready);
    assert!(result.findings.iter().any(|row| row.finding.code == "WIZ_ACCESSORY_LINK"));
}

#[test]
fn pen_head_writes_a_pen_lift_servo_and_plotting_process() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let tool = &mut request.design.tools[0];
    tool.catalogue_id = "pen_servo_lift".into();
    tool.params.clear();
    let result = evaluate(&request, &catalogue);
    assert!(result.ready, "{:#?} {:#?}", result.findings, result.definition_findings);
    let definition = result.definition_preview.unwrap();
    let findings = validate(&definition, &[]);
    assert!(findings.is_empty(), "{findings:#?}");
    use bench_config::definition::PeripheralDefinition as P;
    assert!(definition.peripherals.iter().any(|row| matches!(row, P::Servo(_))));
    assert!(definition
        .processes
        .iter()
        .any(|row| row.process == bench_config::definition::ProcessKind::Plotting));
    assert_eq!(definition.tools[0].accepts, [bench_config::definition::ToolKind::Pen]);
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
}
