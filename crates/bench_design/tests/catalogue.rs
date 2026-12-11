//! Catalogue data, parameter resolution and user overlay checks.
#![allow(clippy::float_cmp)] // generated dimensions are asserted exactly: generation is deterministic
use bench_config::definition::Shape;
use bench_design::{thumbnail_png, AxisPulseScale, Catalogue, CatalogueValue, MotorPulseSource};
use std::collections::BTreeMap;
use std::fs;

const ROUTER: &str = include_str!("../catalogue/tool/spindle_trim_router.toml");

#[test]
fn embedded_catalogue_validates_and_evaluates_every_entry() {
    let catalogue = Catalogue::built_in().unwrap();
    assert!(catalogue.view().entries.len() >= 350);
    assert_eq!(catalogue.view().version, Catalogue::built_in().unwrap().view().version);
    for entry in &catalogue.view().entries {
        assert!(!entry.evaluate(&BTreeMap::new()).unwrap().visuals.is_empty(), "{}", entry.id);
        assert!(thumbnail_png(entry).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"), "{}", entry.id);
        for preset in &entry.presets {
            entry.evaluate(&preset.values).unwrap();
        }
    }
}

#[test]
fn clamp_geometry_follows_the_selected_diameter() {
    let catalogue = Catalogue::built_in().unwrap();
    let router = catalogue.get("spindle_trim_router").unwrap();
    let selected = BTreeMap::from([("diameter_mm".to_owned(), CatalogueValue::Number(80.0))]);
    let resolved = router.evaluate(&selected).unwrap();
    assert!(matches!(resolved.visuals[0].shape, Shape::Cylinder { radius, .. } if radius == 40.0));
    let invalid = BTreeMap::from([("diameter_mm".to_owned(), CatalogueValue::Number(-80.0))]);
    assert!(router.evaluate(&invalid).unwrap_err().contains("params.diameter_mm"));
}

#[test]
fn drive_scale_uses_selected_geometry_and_motor() {
    let catalogue = Catalogue::built_in().unwrap();
    let stepper = MotorPulseSource::Stepper { full_steps_per_rev: 200, microsteps: 16 };
    let servo = MotorPulseSource::Servo { pulses_per_rev: 3600.0 };
    let empty = BTreeMap::new();
    for (id, expected) in [("belt_gt2", 80.0), ("ball_screw", 800.0), ("linear_motor", 1000.0)] {
        let scale = catalogue.get(id).unwrap().pulse_scale(&empty, stepper).unwrap();
        assert_eq!(scale, AxisPulseScale::PerMillimetre(expected));
    }
    let lead = BTreeMap::from([("lead_mm".to_owned(), CatalogueValue::Number(8.0))]);
    assert_eq!(
        catalogue.get("ball_screw").unwrap().pulse_scale(&lead, stepper).unwrap(),
        AxisPulseScale::PerMillimetre(400.0)
    );
    assert_eq!(
        catalogue.get("direct_drive_rotary").unwrap().pulse_scale(&empty, servo).unwrap(),
        AxisPulseScale::PerDegree(10.0)
    );
    let expected = 9600.0 / (40.0 * std::f64::consts::PI);
    let found = catalogue.get("rack_pinion_helical").unwrap().pulse_scale(&empty, stepper).unwrap();
    assert!(matches!(found, AxisPulseScale::PerMillimetre(scale) if (scale - expected).abs() < 1e-10));
    let fractional_teeth = BTreeMap::from([("pulley_teeth".to_owned(), CatalogueValue::Number(20.5))]);
    assert!(catalogue.get("belt_gt2").unwrap().pulse_scale(&fractional_teeth, stepper).is_err());
}

#[test]
fn frame_estimates_scale_with_the_unsupported_span() {
    let catalogue = Catalogue::built_in().unwrap();
    let frame = &catalogue.get("corexy").unwrap().architecture.as_ref().unwrap().frame_classes[0];
    let reference = frame.reference_span_mm.unwrap();
    let [first, second, axial] = frame.stiffness_n_per_mm.unwrap();
    assert_eq!(frame.stiffness_at_span(2.0 * reference), Some([first / 8.0, second / 8.0, axial / 2.0]));
    assert_eq!(frame.moving_beam_mass_kg(1000.0), frame.moving_mass_kg_per_m);
    assert!(frame.stiffness_at_span(0.0).is_none());
}

#[test]
fn bad_overrides_do_not_replace_the_builtin_and_extensions_are_versioned() {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("catalogue/tool");
    fs::create_dir_all(&tools).unwrap();
    let baseline = Catalogue::built_in().unwrap();
    let original = baseline.get("spindle_trim_router").unwrap();
    fs::write(tools.join("spindle_trim_router.toml"), ROUTER.replace("params", "misspelled_params")).unwrap();
    let unchanged = Catalogue::load(dir.path()).unwrap();
    assert_eq!(unchanged.get(&original.id), Some(original));
    assert_eq!(unchanged.view().version, baseline.view().version);
    assert_eq!(unchanged.view().warnings[0].path, "tool/spindle_trim_router.toml");
    assert!(unchanged.view().warnings[0].message.contains("misspelled_params"));

    let valid = format!(
        "{}\n[shop]\nfuture_key = true\n[item]\nstock_id = \"my_spindle\"\n",
        ROUTER
            .replace("Trim-router spindle", "My trim router")
            .replace("support = \"simulated\"", "support = \"planned\"")
    );
    fs::write(tools.join("spindle_trim_router.toml"), valid).unwrap();
    let loaded = Catalogue::load(dir.path()).unwrap();
    let entry = loaded.get(&original.id).unwrap();
    assert_eq!(entry.name, "My trim router");
    assert!(entry.shop.is_some());
    assert!(entry.item.is_some());
    assert!(loaded.view().warnings.is_empty());
    assert_ne!(loaded.view().version, baseline.view().version);
    let public = serde_json::to_value(entry).unwrap();
    assert!(public.get("shop").is_none() && public.get("item").is_none());
}

#[test]
fn cycles_and_dangling_relations_have_path_specific_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("catalogue/tool");
    fs::create_dir_all(&tools).unwrap();
    for (id, target) in [
        ("cycle_a", "cycle_b"),
        ("cycle_b", "cycle_a"),
        ("missing", "does_not_exist"),
        ("depends", "missing"),
    ] {
        let text = ROUTER.replacen(
            "id = \"spindle_trim_router\"",
            &format!("id = \"{id}\"\nrequires = [\"{target}\"]"),
            1,
        );
        fs::write(tools.join(format!("{id}.toml")), text).unwrap();
    }
    let catalogue = Catalogue::load(dir.path()).unwrap();
    for id in ["cycle_a", "cycle_b", "missing", "depends"] {
        assert!(catalogue.get(id).is_none());
        assert!(catalogue
            .view()
            .warnings
            .iter()
            .any(|issue| issue.path == format!("tool/{id}.toml") && issue.message.starts_with("requires")));
    }
}
