//! Spec 08 CFG_W001 and CFG_W011: the offered addition gives a valid machine without the finding.
use bench_config::check::{check_compatibility, BoardInputs, ConfigInput, Suggestion};
use bench_config::smoothie::ConfigDocument;
use bench_config::{machine_template, validate, DefinitionValidation, MachineDefinition};
use bench_types::BoardId;

fn merge(target: &mut serde_json::Value, patch: serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(target), serde_json::Value::Object(patch)) => {
            for (key, value) in patch {
                if value.is_null() {
                    target.remove(&key);
                } else {
                    merge(target.entry(key).or_insert(serde_json::Value::Null), value);
                }
            }
        }
        (target, patch) => *target = patch,
    }
}

#[test]
fn offered_additions_remove_their_finding() {
    let config = ConfigDocument::parse_str(
        "[laser]\nenable = true\npwm_pin = PB1\n\n[switch]\nmist.enable = true\nmist.output_pin = PB2\n",
    );
    let board = BoardId::from_index(0);
    let mut definition = machine_template("mill_3axis_300").expect("template").definition().expect("valid");
    for module in ["laser", "switch.mist"] {
        let check = |definition: &MachineDefinition| {
            check_compatibility(
                definition,
                &[BoardInputs {
                    board_id: &board,
                    config: ConfigInput::Present(&config),
                    card_empty: false,
                    simulation: None,
                    config_override: None,
                    declared: None,
                    booted_hashes: None,
                }],
            )
        };
        let wanted = format!("{module:?}");
        let report = check(&definition);
        let patch = report
            .findings
            .iter()
            .filter(|f| format!("{:?}", f.subject).contains(&wanted))
            .flat_map(|f| &f.suggestions)
            .find_map(|s| match s {
                Suggestion::AddPeripheral { patch, .. } => Some(patch.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no addition offered for {module}: {:#?}", report.findings));
        let mut value = serde_json::to_value(&definition).expect("json");
        merge(&mut value, patch);
        definition = serde_json::from_value(value).expect("definition");
        let errors = DefinitionValidation::new(validate(&definition, &[])).errors;
        assert!(errors.is_empty(), "{module}: {errors:?}");
        let after = check(&definition);
        assert!(
            !after.findings.iter().any(|f| {
                (f.code == "CFG_W001" || f.code == "CFG_W011") && format!("{:?}", f.subject).contains(&wanted)
            }),
            "{module}: {:#?}",
            after.findings
        );
    }
}

#[test]
fn other_steps_in_the_machine_than_in_the_file_are_reported() {
    let board = BoardId::from_index(0);
    let mut definition = machine_template("mill_3axis_300").expect("template").definition().expect("valid");
    definition.actuators[0].steps_per_unit = Some(123.0);
    let reported = |text: &str| {
        let config = ConfigDocument::parse_str(text);
        check_compatibility(
            &definition,
            &[BoardInputs {
                board_id: &board,
                config: ConfigInput::Present(&config),
                card_empty: false,
                simulation: None,
                config_override: None,
                declared: None,
                booted_hashes: None,
            }],
        )
        .findings
        .iter()
        .any(|finding| finding.code == "CFG_W016")
    };
    assert!(reported("[actuator]\nalpha.steps_per_mm = 400\n"));
    assert!(!reported("[actuator]\nalpha.steps_per_mm = 123\n"));
}
