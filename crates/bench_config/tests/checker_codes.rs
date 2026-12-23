//! One firing case per module, pin and warning rule of spec 08 8.9; where a config fix is offered it clears the
//! finding.
use bench_config::check::{
    check_compatibility, BoardInputs, CompatibilityReport, ConfigInput, Subject, Suggestion,
};
use bench_config::smoothie::{apply_edits, generate_config, ConfigDocument, ConfigEdit};
use bench_config::{MachineDefinition, MACHINE_TEMPLATES};
use bench_types::BoardId;
use serde_json::{json, Value};

type Change = fn(&mut Value);

fn template(id: &str) -> MachineDefinition {
    MACHINE_TEMPLATES.iter().find(|t| t.template_id == id).unwrap().definition().unwrap()
}

fn report(definition: &MachineDefinition, text: &str, config_override: Option<&str>) -> CompatibilityReport {
    let board = BoardId::from_index(0);
    let document = ConfigDocument::parse_str(text);
    let inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Present(&document),
        card_empty: false,
        simulation: None,
        config_override,
        declared: None,
        booted_hashes: None,
    };
    check_compatibility(definition, &[inputs])
}

fn edit(text: &str, edits: &[(&str, &str, &str)]) -> String {
    let edits: Vec<ConfigEdit> = edits
        .iter()
        .map(|(section, key, value)| ConfigEdit::SetKey {
            section: (*section).into(),
            key: (*key).into(),
            value: (*value).into(),
        })
        .collect();
    String::from_utf8(apply_edits(&ConfigDocument::parse_str(text), &edits).unwrap()).unwrap()
}

struct Case {
    code: &'static str,
    template: &'static str,
    /// Applied to the definition after `config.ini` was generated from the unchanged one.
    machine: Option<Change>,
    config: fn(&str) -> String,
    config_override: Option<&'static str>,
    /// A config fix is offered and clears the finding.
    fixable: bool,
}

const SAME: fn(&str) -> String = str::to_owned;

fn case(code: &'static str, template: &'static str, config: fn(&str) -> String) -> Case {
    Case { code, template, machine: None, config, config_override: None, fixable: false }
}

fn run(case: &Case) {
    let original = template(case.template);
    let text = generate_config(&original, &BoardId::from_index(0)).unwrap();
    let definition = match case.machine {
        Some(change) => {
            let mut value = serde_json::to_value(&original).unwrap();
            change(&mut value);
            serde_json::from_value(value).unwrap_or_else(|e| panic!("{}: {e}", case.code))
        }
        None => original,
    };
    let broken = (case.config)(&text);
    let found = report(&definition, &broken, case.config_override);
    let finding = found.findings.iter().find(|f| f.code == case.code).unwrap_or_else(|| {
        let codes: Vec<&str> = found.findings.iter().map(|f| f.finding_id.as_str()).collect();
        panic!("{} did not fire on {}: {codes:?}\n{broken}", case.code, case.template)
    });
    if case.fixable {
        let edits = finding
            .suggestions
            .iter()
            .find_map(|s| match s {
                Suggestion::EditConfig { edits, .. } => Some(edits),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{}: no config fix", finding.finding_id));
        let fixed = apply_edits(&ConfigDocument::parse_str(&broken), edits).unwrap();
        let after = report(&definition, &String::from_utf8(fixed).unwrap(), case.config_override);
        assert!(
            after.findings.iter().all(|f| f.finding_id != finding.finding_id),
            "{} stays after its fix",
            finding.finding_id
        );
    }
}

/// The first peripheral of `kind`.
fn peripheral<'a>(machine: &'a mut Value, kind: &str) -> &'a mut Value {
    machine["peripherals"].as_array_mut().unwrap().iter_mut().find(|p| p["type"] == kind).unwrap()
}

fn remove_kind(machine: &mut Value, kind: &str) {
    machine["peripherals"].as_array_mut().unwrap().retain(|p| p["type"] != kind);
}

fn add_changer(machine: &mut Value) {
    machine["peripherals"].as_array_mut().unwrap().push(json!({
        "type": "tool_changer", "peripheral_id": "atc", "kind": "carousel", "spindle": "spindle",
        "drawbar_pin": "PG6", "tool_present_input": "PG7"
    }));
}

#[test]
fn tool_two_conflicts_with_the_hybrid_mills_c_axis() {
    let definition = template("hybrid_mill_extruder");
    let generated = generate_config(&definition, &BoardId::from_index(0)).unwrap();
    let conflicts = |text: &str| {
        report(&definition, text, None)
            .findings
            .iter()
            .any(|finding| finding.code == "CFG_E003" && finding.subject == (Subject::Actuator { id: 5 }))
    };
    assert!(!conflicts(&generated), "tool one is on the dedicated extruder actuator");
    let aliased = edit(&generated, &[("extruder", "extruder_1.tool_id", "2")]);
    assert!(conflicts(&aliased), "tool two would repurpose the machine's C actuator");
    let disabled = edit(&aliased, &[("extruder", "extruder_1.enable", "false")]);
    assert!(!conflicts(&disabled), "disabled modules do not claim an actuator");
}

#[test]
fn rotary_xy_mirroring_uses_firmware_boolean_values() {
    use bench_config::definition::{KinematicsDefinition, RotaryDeltaKinematics};

    let mut definition = template("delta_printer_r120");
    let incompatible = |definition: &MachineDefinition, text: &str| {
        report(definition, text, None).findings.iter().any(|finding| finding.code == "CFG_E011")
    };
    for mirror_xy in [false, true] {
        definition.kinematics =
            KinematicsDefinition::RotaryDelta(RotaryDeltaKinematics { mirror_xy, ..Default::default() });
        let generated = generate_config(&definition, &BoardId::from_index(0)).unwrap();
        assert!(!incompatible(&definition, &generated));
        for (written, actual) in [("t", true), ("1", true), ("f", false), ("0", false)] {
            let config = edit(&generated, &[("rotary delta", "delta_mirror_xy", written)]);
            assert_eq!(incompatible(&definition, &config), mirror_xy != actual, "{written}");
        }
        let missing = generated.replace(&format!("delta_mirror_xy = {mirror_xy}\n"), "");
        assert_eq!(incompatible(&definition, &missing), !mirror_xy);
    }
}

#[test]
fn module_rules_fire_and_their_fixes_clear_them() {
    let fix = |mut c: Case| {
        c.fixable = true;
        c
    };
    let cases = [
        fix(case("CFG_E001", "laser_corexy_400", |t| edit(t, &[("laser", "enable", "false")]))),
        fix(case("CFG_E002", "mill_3axis_300", |t| edit(t, &[("switch", "spindle.enable", "false")]))),
        fix(case("CFG_E003", "corexy_printer_250", |t| edit(t, &[("extruder", "extruder.enable", "false")]))),
        fix(case("CFG_E003", "hybrid_mill_extruder", |t| {
            edit(t, &[("extruder", "extruder_1.tool_id", "5")])
        })),
        fix(case("CFG_E009", "mill_3axis_300", |t| edit(t, &[("zprobe", "enable", "false")]))),
        Case { machine: Some(add_changer), ..fix(case("CFG_E010", "mill_3axis_300", SAME)) },
        fix(case("CFG_E011", "delta_printer_r120", |t| edit(t, &[("linear delta", "arm_length", "999")]))),
        fix(case("CFG_E012", "corexy_printer_250", |t| {
            edit(t, &[("temperature control", "bed.enable", "false")])
        })),
        fix(case("CFG_W015", "mill_3axis_300", |t| edit(t, &[("network", "enable", "false")]))),
    ];
    for case in &cases {
        run(case);
    }
}

#[test]
fn pin_and_definition_rules_fire() {
    let cases = [
        // The probe's pin is given to a switch and the probe is switched off.
        Case {
            machine: Some(|m| {
                peripheral(m, "spindle")["enable_pin"] = json!("PG9");
            }),
            ..case("CFG_E008", "mill_3axis_300", |t| edit(t, &[("endstops", "minx.pin", "PG9")]))
        },
        Case { machine: Some(|m| remove_kind(m, "heater")), ..case("CFG_E015", "corexy_printer_250", SAME) },
    ];
    for case in &cases {
        run(case);
    }
}

#[test]
fn warnings_and_facts_fire() {
    let machine = |change: Change, c: Case| Case { machine: Some(change), ..c };
    let cases = [
        machine(|m| remove_kind(m, "laser"), case("CFG_W001", "laser_corexy_400", SAME)),
        case("CFG_W002", "mill_3axis_300", |t| edit(t, &[("actuator", "delta.steps_per_mm", "100")])),
        case("CFG_W003", "mill_3axis_300", |t| t.replace("[network]\n", "[network]\nenable = true\n")),
        case("CFG_W004", "mill_3axis_300", |t| format!("{t}\n[general]\ngrbl_mode = true\n")),
        case("CFG_W005", "laser_corexy_400", |t| edit(t, &[("laser", "pwm_pin", "nc")])),
        case("CFG_W006", "mill_3axis_300", |t| edit(t, &[("switch", "spindle_pwm.output_type", "digital")])),
        case("CFG_W007", "mill_3axis_300", |t| edit(t, &[("endstops", "minx.enable", "false")])),
        case("CFG_W008", "mill_3axis_300", |t| edit(t, &[("endstops", "minx.max_travel", "5")])),
        case("CFG_W009", "corexy_printer_250", |t| edit(t, &[("temperature control", "bed.max_temp", "20")])),
        case("CFG_W010", "corexy_printer_250", |t| {
            edit(t, &[("extruder", "extruder.filament_diameter", "2.85")])
        }),
        case("CFG_W011", "mill_3axis_300", |t| {
            edit(t, &[("switch", "extra.enable", "true"), ("switch", "extra.output_pin", "PG10")])
        }),
        machine(
            |m| {
                m["peripherals"].as_array_mut().unwrap().push(json!({
                    "type": "relay", "peripheral_id": "lamp", "output_pin": "PG11",
                    "purpose": "lights"
                }));
            },
            case("CFG_W012", "mill_3axis_300", SAME),
        ),
        case("CFG_W030", "mill_3axis_300", |t| {
            edit(t, &[("switch", "drawbar.enable", "true"), ("switch", "drawbar.output_pin", "PG10")])
        }),
        machine(|m| remove_kind(m, "heater"), case("CFG_W031", "corexy_printer_250", SAME)),
        case("CFG_W032", "mill_3axis_300", |t| edit(t, &[("actuator", "alpha.steps_per_mm", "0.5")])),
        machine(
            |m| {
                let first = &mut m["inputs"].as_array_mut().unwrap()[0];
                let level = first["active_level"].as_bool().unwrap();
                first["active_level"] = json!(!level);
            },
            case("CFG_W041", "mill_3axis_300", SAME),
        ),
        machine(
            |m| {
                m["inputs"].as_array_mut().unwrap().push(json!({
                    "input_id": "button", "pin": "PG12", "active_level": true,
                    "kind": { "static": { "level": false } }
                }));
            },
            case("CFG_W042", "mill_3axis_300", SAME),
        ),
        machine(
            |m| {
                m["kinematics"] = json!({
                    "type": "linear_matrix", "inputs": [0, 1, 2], "outputs": ["x", "y", "z"],
                    "matrix_actuator_from_joint": [[1.0, 0.0, 3.0], [1.0, 0.0, -3.0], [0.0, 1.0, 0.0]]
                });
            },
            case("CFG_W043", "mill_3axis_300", SAME),
        ),
        case("CFG_I002", "mill_3axis_300", |t| format!("{t}\n[planner]\nqueue_size = 32\n")),
        Case {
            config_override: Some("M92 X100\n"),
            ..case("CFG_I006", "mill_3axis_300", |t| edit(t, &[("general", "config-override", "true")]))
        },
    ];
    for case in &cases {
        run(case);
    }
}

#[test]
fn fork_feedback_requires_distinct_inputs_and_enabled_switches() {
    let mut definition = template("mill_atc_300");
    let board = BoardId::from_index(0);
    let config = generate_config(&definition, &board).unwrap();
    let has = |machine: &MachineDefinition, text: &str, code: &str| {
        report(machine, text, None).findings.iter().any(|f| f.code == code)
    };
    assert!(!has(&definition, &config, "CFG_E015"));
    assert!(!has(&definition, &config, "CFG_E010"));
    for id in ["holder_present", "drawbar_closed"] {
        let key = format!("atc_feedback_{id}.enable");
        let broken = edit(&config, &[("switch", &key, "false")]);
        assert!(has(&definition, &broken, "CFG_E010"));
    }
    let input = definition.inputs.iter_mut().find(|i| i.input_id.as_str() == "holder_present").unwrap();
    input.active_level = false;
    assert!(generate_config(&definition, &board).unwrap().contains("PE10!"));
    for pin in ["PE1", "PE11", "PD0"] {
        let input = definition.inputs.iter_mut().find(|i| i.input_id.as_str() == "holder_present").unwrap();
        input.pin = bench_config::definition::PinRef::new(pin);
        assert!(has(&definition, &config, "CFG_E015"), "{pin}");
    }
}
