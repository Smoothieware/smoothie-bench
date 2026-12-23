//! The shipped templates parse, carry their id, and validate with no finding of any severity.
use super::support::{board, codes};
use bench_config::definition::{KinematicsDefinition, PeripheralDefinition};
use bench_config::{check_declared_actuators, check_meshes, machine_template, validate, MACHINE_TEMPLATES};
use bench_types::{ActuatorId, BoardId};

#[test]
fn the_templates_are_embedded() {
    let ids: Vec<&str> = MACHINE_TEMPLATES.iter().map(|t| t.template_id).collect();
    assert_eq!(
        ids,
        [
            "mill_3axis_300",
            "lathe_desktop",
            "lathe_bench",
            "corexy_printer_250",
            "delta_printer_r120",
            "router_1300",
            "delta_spindle",
            "plotter_a3",
            "plotter_corexy_400",
            "laser_corexy_400",
            "mill_5axis_trunnion",
            "mill_5axis_head",
            "hybrid_mill_extruder",
            "pick_place_scara",
            "bedslinger_220",
            "laser_co2_600",
            "mill_atc_300",
            "pick_place_gantry",
            "prusa_mk4s",
            "prusa_core_one",
            "ultimaker_s5",
            "glowforge_pro",
            "epilog_zing_24",
            "universal_vls660",
            "trotec_speedy_400",
            "haas_vf2",
            "haas_mini_mill",
            "tormach_pcnc_1100",
            "shapeoko_5_pro",
            "onefinity_journeyman",
            "shopbot_prsalpha",
            "signstech_1060",
            "makera_carvera",
            "makera_carvera_air",
            "makera_z1",
            "makera_z1_pro",
            "makera_a1s",
            "makera_a1s_atc"
        ]
    );
    assert!(machine_template("plotter_a4").is_none());
}

#[test]
fn templates_validate_cleanly_without_and_with_their_board() {
    for template in MACHINE_TEMPLATES {
        let definition = template.definition().unwrap_or_else(|e| panic!("{}: {e}", template.template_id));
        assert_eq!(definition.machine_id.as_str(), template.template_id);
        for boards in [
            vec![],
            vec![board(0, template.template_id)],
            vec![board(0, template.template_id), board(1, "other")],
        ] {
            let findings = validate(&definition, &boards);
            assert!(
                findings.is_empty(),
                "{} with {} boards: {findings:#?}",
                template.template_id,
                boards.len()
            );
        }
        assert!(check_meshes(&definition, &|_| false).is_empty(), "templates use primitive shapes only");
        let declared: Vec<ActuatorId> = definition.actuators.iter().map(|a| a.actuator).collect();
        assert!(check_declared_actuators(&definition, &BoardId::from_index(0), &declared).is_empty());
    }
}

#[test]
fn visual_material_accepts_legacy_null_and_preserves_named_parts() {
    use bench_config::definition::VisualDefinition;
    let legacy = serde_json::json!({"shape": {"sphere": {"radius": 1.0}}, "material_name": null});
    let mut visual: VisualDefinition = serde_json::from_value(legacy).unwrap();
    let compact = serde_json::to_value(&visual).unwrap();
    assert!(compact.get("material_name").is_none());
    assert_eq!(serde_json::from_value::<VisualDefinition>(compact).unwrap(), visual);
    visual.material_name = Some("fork:drawbar".into());
    assert_eq!(serde_json::to_value(visual).unwrap()["material_name"], "fork:drawbar");
}

/// The server hands a definition to the simulator in one local packet (about 200 kB can be sent at once).
#[test]
fn every_template_fits_in_one_control_message() {
    let too_big: Vec<String> = MACHINE_TEMPLATES
        .iter()
        .filter_map(|template| {
            let size = serde_json::to_string(&template.definition().unwrap()).unwrap().len();
            (size >= 170_000).then(|| format!("{}: {size} bytes", template.template_id))
        })
        .collect();
    assert!(too_big.is_empty(), "templates over the control message limit: {too_big:?}");
}

#[test]
fn template_contents_match_spec_3_15() {
    let mill = super::support::mill();
    assert_eq!(mill.kinematics, KinematicsDefinition::Cartesian);
    assert_eq!(mill.axes.len(), 3);
    assert!(mill.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::Spindle(_))));
    assert_eq!(mill.probes.len(), 1);

    let printer = super::support::corexy();
    let KinematicsDefinition::LinearMatrix(matrix) = &printer.kinematics else {
        panic!("corexy is a linear matrix")
    };
    assert!(matrix.inverse().is_some());
    let kinds: Vec<&str> = printer
        .peripherals
        .iter()
        .map(|p| match p {
            PeripheralDefinition::Extruder(_) => "extruder",
            PeripheralDefinition::Heater(_) => "heater",
            PeripheralDefinition::Fan(_) => "fan",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["extruder", "heater", "heater", "fan"]);
    assert!(codes(&validate(&printer, &[])).is_empty());
}
