//! Part of `router_generation`: catalogue tools, probes, cameras and trims.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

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
