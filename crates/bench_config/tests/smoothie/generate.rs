//! Generators: template golden files, clean re-parse, and a checker with no errors or warnings on generated files
//! (templates and a property over random Cartesian and CoreXY definitions).
use super::support::{board0, cases, check_files, corexy, mill, problems, Rng};
use bench_config::definition::{AxisEnd, HomeDirection, PeripheralDefinition};
use bench_config::smoothie::{
    check_module_policy, generate_config, generate_simulation_ini, ConfigDocument, SimulationDocument,
};
use bench_config::{MachineDefinition, MACHINE_TEMPLATES};

/// Generates both files for board0, asserts a clean re-parse and an error- and warning-free check.
fn generate_and_check(definition: &MachineDefinition, label: &str) -> (String, Option<String>) {
    let config = generate_config(definition, &board0()).unwrap_or_else(|e| panic!("{label}: {e}"));
    let simulation = generate_simulation_ini(definition, &board0());
    let document = ConfigDocument::parse_str(&config);
    // A Makera card holds the firmware's own `key value` settings, not Smoothie V2 ini.
    let makera = definition.controller.makera_model().is_some();
    if !makera {
        assert!(document.diagnostics.is_empty(), "{label}: {:?}\n{config}", document.diagnostics);
        assert!(check_module_policy(&document).is_empty(), "{label}");
    }
    let parsed_simulation = simulation.as_deref().map(|s| SimulationDocument::parse(s.as_bytes()));
    if let Some(parsed) = &parsed_simulation {
        assert!(parsed.problems.is_empty(), "{label}: {:?}", parsed.problems);
    }
    let report = check_files(definition, Some(&document), parsed_simulation.as_ref());
    let found = problems(&report);
    assert!(found.is_empty(), "{label}: {found:#?}\n{config}");
    (config, simulation)
}

/// Prints what the generator makes of every template as JSON Lines (`type`, `template`, `config_ini`,
/// `simulation_ini`), for `tools/machine_models/copy_generated_pairs.py` to store next to each `machine.toml` after a
/// definition changed (the remote build cannot write into the source tree). Run with
/// `cargo test -p bench_config --test smoothie -- --ignored --nocapture print_generated_template_pairs`.
#[test]
#[ignore = "prints files for a tool; run on demand"]
fn print_generated_template_pairs() {
    for template in MACHINE_TEMPLATES {
        let definition = template.definition().unwrap();
        let (config, simulation) = generate_and_check(&definition, template.template_id);
        let line = serde_json::json!({
            "type": "artifact",
            "template": template.template_id,
            "config_ini": config,
            "simulation_ini": simulation,
        });
        println!("{line}");
    }
}

#[test]
fn control_panel_mills_use_the_embedded_file_and_homing_dialect() {
    let mut definition =
        MACHINE_TEMPLATES.iter().find(|t| t.template_id == "mill_atc_300").unwrap().definition().unwrap();
    assert!(generate_config(&definition, &board0()).unwrap().contains("\ngrbl_mode = false\n"));
    for link in &mut definition.tree.links {
        link.visual
            .retain(|v| !v.material_name.as_deref().is_some_and(|tag| tag.starts_with("screen:control:")));
    }
    assert!(generate_config(&definition, &board0()).unwrap().contains("\ngrbl_mode = true\n"));
}

#[test]
fn template_pairs_match_the_generator_and_check_clean() {
    for template in MACHINE_TEMPLATES {
        let definition = template.definition().unwrap();
        let (config, simulation) = generate_and_check(&definition, template.template_id);
        assert!(
            config == template.config_ini,
            "{}: templates/{}/config.ini differs from the generator; generated:\n{config}",
            template.template_id,
            template.template_id
        );
        assert!(
            simulation.as_deref() == template.simulation_ini,
            "{}: simulation.ini differs; generated:\n{}",
            template.template_id,
            simulation.as_deref().unwrap_or("(none)")
        );
        if definition.controller.makera_model().is_none() {
            let document = ConfigDocument::parse_str(template.config_ini);
            assert!(check_module_policy(&document).is_empty());
        }
    }
}

#[test]
fn simulation_ini_has_fixed_key_order_and_no_comments() {
    let text = generate_simulation_ini(&corexy(), &board0()).unwrap();
    assert!(
        text.starts_with("[thermal]\nhotend.heater_pin = PE0\nhotend.sensor_channel = ADC1_1\n"),
        "{text}"
    );
    assert!(!text.contains('#') && !text.contains(';'));
    let keys: Vec<&str> = text
        .lines()
        .skip(1)
        .filter(|l| l.starts_with("hotend."))
        .map(|l| l.split(" = ").next().unwrap().trim_start_matches("hotend."))
        .collect();
    let order = [
        "heater_pin",
        "sensor_channel",
        "active_level",
        "ambient_c",
        "time_constant_seconds",
        "full_power_rise_c",
        "initial_c",
        "reference_ohms",
        "reference_c",
        "beta_kelvin",
        "parallel_ohms",
        "pullup_ohms",
        "sensor_lag_seconds",
        "heater_fault",
        "sensor_fault",
    ];
    let expected: Vec<&str> = order.iter().copied().filter(|k| keys.contains(k)).collect();
    assert_eq!(keys, expected);
    assert!(generate_simulation_ini(&mill(), &board0()).is_none(), "no heaters: no file");
}

#[test]
fn config_writes_explicit_heater_pins() {
    let config = generate_config(&corexy(), &board0()).unwrap();
    for line in [
        "hotend.thermistor_pin = ADC1_1",
        "hotend.heater_pin = PE0",
        "bed.heater_pin = PE3",
        "arm_solution = corexy",
        "ip_address = auto",
    ] {
        assert!(config.contains(line), "{line}\n{config}");
    }
}

#[test]
fn missing_steps_is_a_generator_error() {
    let mut definition = mill();
    definition.actuators[1].steps_per_unit = None;
    let error = generate_config(&definition, &board0()).unwrap_err();
    assert!(error.to_string().contains("actuator 1"), "{error}");
}

fn randomise(definition: &mut MachineDefinition, rng: &mut Rng) {
    for binding in &mut definition.actuators {
        binding.steps_per_unit = Some(rng.range(1.0, 2000.0));
    }
    for axis in &mut definition.axes {
        axis.max_speed = rng.range(1.0, 500.0);
        axis.max_acceleration = rng.range(1.0, 5000.0);
        axis.min = rng.range(-200.0, 0.0);
        axis.max = axis.min + rng.range(10.0, 1000.0);
        axis.home_direction = *rng.pick(&[HomeDirection::Min, HomeDirection::Max]);
        axis.home_position = if axis.home_direction == HomeDirection::Min { axis.min } else { axis.max };
    }
    for endstop in &mut definition.endstops {
        endstop.end = *rng.pick(&[AxisEnd::Min, AxisEnd::Max]);
    }
    for input in &mut definition.inputs {
        input.active_level = rng.flip();
    }
    for peripheral in &mut definition.peripherals {
        match peripheral {
            PeripheralDefinition::Heater(heater) => {
                heater.max_temp_c = rng.range(50.0, 400.0);
                heater.thermal.ambient_c = rng.range(10.0, 40.0);
                heater.thermal.beta_kelvin = rng.range(3000.0, 5000.0);
                heater.thermal.sensor_lag_seconds = rng.flip().then(|| rng.range(0.0, 5.0));
            }
            PeripheralDefinition::Extruder(extruder) => extruder.filament_diameter_mm = rng.range(1.0, 3.0),
            _ => {}
        }
    }
    if rng.flip() {
        let keep = rng.below(definition.peripherals.len() as u64 + 1) as usize;
        let removed: Vec<String> =
            definition.peripherals.iter().skip(keep).map(|p| p.peripheral_id().to_owned()).collect();
        definition.peripherals.truncate(keep);
        // An extruder cannot stay without its hot end.
        let heaters: Vec<String> =
            definition.peripherals.iter().map(|p| p.peripheral_id().to_owned()).collect();
        let orphans: Vec<String> = definition
            .peripherals
            .iter()
            .filter_map(|p| match p {
                PeripheralDefinition::Extruder(e) if !heaters.contains(&e.hotend) => {
                    Some(e.peripheral_id.clone())
                }
                _ => None,
            })
            .collect();
        definition.peripherals.retain(|p| !orphans.iter().any(|id| id == p.peripheral_id()));
        let removed: Vec<String> = removed.into_iter().chain(orphans).collect();
        definition.actuators.retain(|a| match &a.role {
            bench_config::definition::ActuatorRole::Extruder { extruder_id } => {
                !removed.contains(extruder_id)
            }
            _ => true,
        });
        let bound: Vec<_> = definition.actuators.iter().map(|a| a.actuator).collect();
        definition.power_on.actuator_positions.retain(|(actuator, _)| bound.contains(actuator));
        if !definition.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::Heater(_))) {
            definition.processes.retain(|p| p.process != bench_config::definition::ProcessKind::Extrusion);
        }
    }
    if rng.flip() {
        definition.probes.clear();
    }
}

#[test]
fn generated_cartesian_and_corexy_definitions_check_clean() {
    let mut rng = Rng::new(0x032b_6e00);
    for case in 0..cases(256) {
        let mut definition = if case % 2 == 0 { mill() } else { corexy() };
        randomise(&mut definition, &mut rng);
        generate_and_check(&definition, &format!("case {case}"));
    }
}
