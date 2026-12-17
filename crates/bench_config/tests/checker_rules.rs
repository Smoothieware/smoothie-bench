//! The module, pin and warning rules of spec 08 8.9, against generated configs of the built-in templates.
use bench_config::check::{check_compatibility, BoardInputs, CompatibilityReport, ConfigInput, Suggestion};
use bench_config::smoothie::{apply_edits, generate_config, ConfigDocument};
use bench_config::{parse_definition, FindingSeverity, MachineDefinition, MACHINE_TEMPLATES};
use bench_types::BoardId;

fn report(definition: &MachineDefinition, text: &str) -> CompatibilityReport {
    let board = BoardId::from_index(0);
    let document = ConfigDocument::parse_str(text);
    let inputs = BoardInputs {
        board_id: &board,
        config: ConfigInput::Present(&document),
        card_empty: false,
        simulation: None,
        config_override: None,
        declared: None,
        booted_hashes: None,
    };
    check_compatibility(definition, &[inputs])
}

fn generated() -> Vec<(String, MachineDefinition, String)> {
    MACHINE_TEMPLATES
        .iter()
        .filter_map(|t| {
            let definition = parse_definition(t.machine_toml).unwrap();
            let text = generate_config(&definition, &BoardId::from_index(0)).ok()?;
            Some((definition.machine_id.as_str().to_owned(), definition, text))
        })
        .collect()
}

#[test]
fn generated_configs_raise_no_error_and_no_warning_but_the_expected_ones() {
    for (id, definition, text) in generated() {
        let unexpected: Vec<String> = report(&definition, &text)
            .findings
            .into_iter()
            // The thermal model lives in simulation.ini, which this check is not given.
            .filter(|f| f.severity != FindingSeverity::Info && f.code != "CFG_W014")
            .map(|f| format!("{} {}", f.finding_id, f.message))
            .collect();
        assert!(unexpected.is_empty(), "{id}: {unexpected:#?}");
    }
}

#[test]
fn a_missing_module_is_reported_and_its_fix_clears_it() {
    let mut fixed = 0;
    for (id, definition, text) in generated() {
        // Disable every module that has an enable key.
        let broken: String =
            text.lines().map(|line| line.replace("enable = true", "enable = false") + "\n").collect();
        let found = report(&definition, &broken);
        for finding in &found.findings {
            let module_rule = ["CFG_E001", "CFG_E002", "CFG_E009", "CFG_E012"].contains(&finding.code);
            if !module_rule {
                continue;
            }
            let Some(Suggestion::EditConfig { edits, .. }) =
                finding.suggestions.iter().find(|s| matches!(s, Suggestion::EditConfig { .. }))
            else {
                panic!("{id}: {} has no config fix", finding.finding_id);
            };
            let bytes = apply_edits(&ConfigDocument::parse_str(&broken), edits).unwrap();
            let after = report(&definition, &String::from_utf8(bytes).unwrap());
            assert!(
                after.findings.iter().all(|f| f.finding_id != finding.finding_id),
                "{id}: {} stays after its fix",
                finding.finding_id
            );
            fixed += 1;
        }
    }
    assert!(fixed > 3, "only {fixed} module findings");
}

#[test]
fn servo_alarm_requires_an_active_high_latching_firmware_input() {
    let def = bench_config::machine_template("haas_mini_mill").unwrap().definition().unwrap();
    let text = generate_config(&def, &BoardId::from_index(0)).unwrap();
    assert!(text.contains("[kill button]\nenable = true\npin = PJ8!"));
    for wrong in [
        text.replace("PJ8!", "PJ8"),
        text.replace("unkill_enable = false", "unkill_enable = true"),
        text.split("[kill button]").next().unwrap().to_owned(),
    ] {
        assert!(report(&def, &wrong).findings.iter().any(|f| f.code == "CFG_E008"));
    }
}
