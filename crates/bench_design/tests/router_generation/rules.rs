//! Part of `router_generation`: accessory wiring, relay commands, ball screw speed and purpose rules.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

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
