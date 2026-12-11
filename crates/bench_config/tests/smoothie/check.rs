//! Checker core: one case per step-3.2b rule, resolution order, report ordering.
use super::support::{board0, check_files, corexy, mill, CONFIG_3D, CONFIG_DELTA};
use bench_config::check::{
    check_compatibility, resolve_board, BoardInputs, BootedHashes, ConfigInput, Declarations,
    DeclaredActuator, Origin, Suggestion,
};
use bench_config::definition::{KinematicsDefinition, PolarKinematics};
use bench_config::smoothie::{generate_config, generate_simulation_ini, ConfigDocument, SimulationDocument};
use bench_config::FindingSeverity;
use bench_types::ActuatorId;

fn codes(report: &bench_config::check::CompatibilityReport) -> Vec<&'static str> {
    let mut codes: Vec<_> = report.findings.iter().map(|f| f.code).collect();
    codes.dedup();
    codes
}

fn generated(definition: &bench_config::MachineDefinition) -> (ConfigDocument, Option<SimulationDocument>) {
    let config = ConfigDocument::parse_str(&generate_config(definition, &board0()).unwrap());
    let simulation =
        generate_simulation_ini(definition, &board0()).map(|s| SimulationDocument::parse(s.as_bytes()));
    (config, simulation)
}

fn with_edit(config: &ConfigDocument, text: &str, from: &str, to: &str) -> ConfigDocument {
    let source = String::from_utf8(config.to_bytes()).unwrap();
    assert!(source.contains(from), "{from} not in {text}");
    ConfigDocument::parse_str(&source.replacen(from, to, 1))
}

#[test]
fn files_only_check_reports_i001() {
    let (config, simulation) = generated(&corexy());
    let report = check_files(&corexy(), Some(&config), simulation.as_ref());
    assert_eq!(codes(&report), vec!["CFG_I001"]);
    assert_eq!(report.findings[0].finding_id, "CFG_I001:file:config.ini");
}

#[test]
fn e004_arm_solution_differs() {
    let report = check_files(&corexy(), Some(&ConfigDocument::parse(CONFIG_3D)), None);
    let e004: Vec<_> = report.with_code("CFG_E004").collect();
    assert_eq!(e004.len(), 1);
    assert_eq!(e004[0].finding_id, "CFG_E004:kinematics:arm_solution");
    assert!(matches!(e004[0].suggestions[0], Suggestion::EditConfig { .. }));
    let delta = check_files(&mill(), Some(&ConfigDocument::parse(CONFIG_DELTA)), None);
    assert_eq!(delta.with_code("CFG_E004").count(), 1);
}

#[test]
fn e005_declared_steps_differ_unless_override() {
    let definition = mill();
    let (config, _) = generated(&definition);
    let board = board0();
    let declared = Declarations { actuators: vec![DeclaredActuator { index: 0, steps_per_mm: 123.0 }] };
    let mut inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Present(&config),
        card_empty: false,
        simulation: None,
        config_override: None,
        declared: Some(&declared),
        booted_hashes: None,
    };
    let report = check_compatibility(&definition, &[inputs]);
    assert_eq!(codes(&report), vec!["CFG_E005"]);
    let with_override = with_edit(&config, "mill", "config-override = false", "config-override = true");
    inputs.config = ConfigInput::Present(&with_override);
    inputs.config_override = Some("M92 X123\n");
    assert_eq!(codes(&check_compatibility(&definition, &[inputs])), vec!["CFG_I006"]);
}

#[test]
fn e006_and_e007_actuator_bindings() {
    let mut definition = mill();
    let (config, _) = generated(&definition);
    definition.actuators[2].actuator = ActuatorId(4);
    let report = check_files(&definition, Some(&config), None);
    assert_eq!(report.with_code("CFG_E006").count(), 1);
    definition.actuators[2].actuator = ActuatorId(1);
    let report = check_files(&definition, Some(&config), None);
    assert_eq!(
        report.with_code("CFG_E007").map(|f| f.finding_id.as_str()).collect::<Vec<_>>(),
        ["CFG_E007:actuator:1"]
    );
}

#[test]
fn e013_e014_e019_thermal_bindings() {
    let definition = corexy();
    let (config, simulation) = generated(&definition);
    let simulation = simulation.unwrap();
    let implicit = with_edit(&config, "corexy", "hotend.heater_pin = PE0\n", "");
    let report = check_files(&definition, Some(&implicit), Some(&simulation));
    assert_eq!(report.with_code("CFG_E013").count(), 1);
    let digital =
        with_edit(&config, "corexy", "hotend.designator", "hotend.sensor = max31855\nhotend.designator");
    assert_eq!(check_files(&definition, Some(&digital), Some(&simulation)).with_code("CFG_E014").count(), 1);
    let moved = with_edit(&config, "corexy", "bed.heater_pin = PE3", "bed.heater_pin = PE1");
    let report = check_files(&definition, Some(&moved), Some(&simulation));
    assert_eq!(
        report.with_code("CFG_E019").map(|f| f.finding_id.as_str()).collect::<Vec<_>>(),
        ["CFG_E019:thermal:bed.heater_pin"]
    );
    let text = simulation.text.replace("bed.heater_pin = PE3", "bed.heater_pin = PD3");
    let on_motion = SimulationDocument::parse(text.replace("PE3", "PD3").as_bytes());
    let config_motion = with_edit(&config, "corexy", "bed.heater_pin = PE3", "bed.heater_pin = PD3");
    let report = check_files(&definition, Some(&config_motion), Some(&on_motion));
    assert!(
        report.with_code("CFG_E019").any(|f| f.message.contains("motion output")),
        "{:#?}",
        report.findings
    );
    assert!(report.boards[0].start_blocked);
}

#[test]
fn e016_polar_has_no_arm_solution() {
    let mut definition = mill();
    definition.kinematics = KinematicsDefinition::Polar(PolarKinematics {
        radius_actuator: ActuatorId(0),
        angle_actuator: ActuatorId(1),
        angle_direction_sign: 1,
        angle_zero_offset_deg: 0.0,
    });
    assert!(generate_config(&definition, &board0()).is_err());
    let report = check_files(&definition, Some(&ConfigDocument::parse(CONFIG_3D)), None);
    assert_eq!(report.with_code("CFG_E016").count(), 1);
}

#[test]
fn e017_and_e018_simulation_conflicts() {
    let definition = corexy();
    let (config, simulation) = generated(&definition);
    let legacy =
        with_edit(&config, "corexy", "[network]", "[simulated thermal]\nhotend.pin = PE0\n\n[network]");
    let report = check_files(&definition, Some(&legacy), simulation.as_ref());
    let e017: Vec<_> = report.with_code("CFG_E017").collect();
    assert_eq!(e017.len(), 1);
    assert!(report.boards[0].start_blocked);
    let mechanical =
        SimulationDocument::parse(format!("{}[axis]\nx.steps = 1\n", simulation.unwrap().text).as_bytes());
    let report = check_files(&definition, Some(&config), Some(&mechanical));
    assert_eq!(report.with_code("CFG_E018").count(), 1);
    assert_eq!(report.with_code("CFG_W040").count(), 1);
}

#[test]
fn e020_endstop_pin_moved() {
    let definition = mill();
    let (config, _) = generated(&definition);
    let moved = with_edit(&config, "mill", "minx.pin = PD0", "minx.pin = PD1");
    let report = check_files(&definition, Some(&moved), None);
    assert_eq!(report.with_code("CFG_E020").count(), 1);
}

#[test]
fn e021_missing_config_unless_card_empty() {
    let definition = mill();
    let report = check_files(&definition, None, None);
    let e021: Vec<_> = report.with_code("CFG_E021").collect();
    assert_eq!(e021.len(), 1);
    assert!(matches!(e021[0].suggestions[0], Suggestion::GenerateConfig { .. }));
    let board = board0();
    let inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Missing,
        card_empty: true,
        simulation: None,
        config_override: None,
        declared: None,
        booted_hashes: None,
    };
    assert_eq!(check_compatibility(&definition, &[inputs]).with_code("CFG_E021").count(), 0);
}

#[test]
fn module_findings_block_the_start() {
    let definition = mill();
    let (config, _) = generated(&definition);
    let dro = with_edit(&config, "mill", "[network]", "[dro]\nx.pin = PA1\n\n[network]");
    let report = check_files(&definition, Some(&dro), None);
    let m008: Vec<_> = report.with_code("CFG_M008").collect();
    assert_eq!(m008.len(), 1);
    assert_eq!(m008[0].finding_id, "CFG_M008:module:dro.x");
    assert!(report.boards[0].start_blocked);
}

#[test]
fn w013_w014_w040() {
    let definition = corexy();
    let (config, simulation) = generated(&definition);
    let board = board0();
    let declared = Declarations::default();
    let inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Present(&config),
        card_empty: false,
        simulation: None,
        config_override: None,
        declared: Some(&declared),
        booted_hashes: Some(BootedHashes { config: Some([0; 32]), simulation: None }),
    };
    let report = check_compatibility(&definition, &[inputs]);
    assert_eq!(report.with_code("CFG_W013").count(), 1);
    assert!(report.boards[0].restart_pending);
    assert_eq!(report.with_code("CFG_W014").count(), 2, "both heaters lack a binding");
    let edited = SimulationDocument::parse(
        simulation.unwrap().text.replace("ambient_c = 25", "ambient_c = 30").as_bytes(),
    );
    let report = check_files(&definition, Some(&config), Some(&edited));
    assert_eq!(codes(&report).into_iter().filter(|c| *c != "CFG_I001").collect::<Vec<_>>(), ["CFG_W040"]);
    assert!(report.findings.iter().all(|f| f.acknowledgeable == (f.severity == FindingSeverity::Warning)));
}

#[test]
fn findings_are_sorted_errors_first() {
    let report = check_files(&corexy(), None, None);
    let ranks: Vec<u8> = report
        .findings
        .iter()
        .map(|f| match f.severity {
            FindingSeverity::Error => 0,
            FindingSeverity::Warning => 1,
            FindingSeverity::Info => 2,
        })
        .collect();
    let mut sorted = ranks.clone();
    sorted.sort_unstable();
    assert_eq!(ranks, sorted);
    assert_eq!(report.summary.errors + report.summary.warnings + report.summary.infos, report.findings.len());
}

#[test]
fn resolution_order_declare_over_config_over_definition() {
    let definition = mill();
    let (config, _) = generated(&definition);
    let board = board0();
    let declared = Declarations { actuators: vec![DeclaredActuator { index: 0, steps_per_mm: 400.0 }] };
    let inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Present(&config),
        card_empty: false,
        simulation: None,
        config_override: None,
        declared: Some(&declared),
        booted_hashes: None,
    };
    let resolved = resolve_board(&definition, &inputs);
    assert_eq!(resolved.actuators[0].steps_per_mm.as_ref().unwrap().origin, Origin::Declare);
    assert!(matches!(resolved.actuators[1].steps_per_mm.as_ref().unwrap().origin, Origin::ConfigIni { .. }));
    let files_absent = BoardInputs { config: ConfigInput::Missing, declared: None, ..inputs };
    let resolved = resolve_board(&definition, &files_absent);
    assert_eq!(resolved.actuators[2].steps_per_mm.as_ref().unwrap().origin, Origin::Definition);
    assert_eq!(resolved.actuators[2].config_name, "gamma");
}
