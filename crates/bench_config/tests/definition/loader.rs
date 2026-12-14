//! TOML loading: schema_version handling, unknown fields, defaults, and file save/load.
use super::support::mill;
use bench_config::definition::{EndstopBasis, InputDefinition, CURRENT_SCHEMA_VERSION};
use bench_config::{load_definition, parse_definition, save_definition, to_toml, DefinitionIoError};

fn with_version(version: &str) -> String {
    machine_template_text().replacen("schema_version = 1", &format!("schema_version = {version}"), 1)
}

fn machine_template_text() -> String {
    bench_config::machine_template("mill_3axis_300").expect("template").machine_toml.to_owned()
}

#[test]
fn newer_schema_version_is_rejected_before_field_checks() {
    let future = CURRENT_SCHEMA_VERSION + 1;
    let text = format!("{}\nfield_from_the_future = 1\n", with_version(&future.to_string()));
    assert_eq!(
        parse_definition(&text),
        Err(DefinitionIoError::SchemaVersionTooNew {
            found: i64::from(future),
            supported: CURRENT_SCHEMA_VERSION
        })
    );
}

#[test]
fn legacy_definition_migrates_without_adding_a_design() {
    let legacy = machine_template_text();
    let migrated = parse_definition(&legacy).expect("old definition");
    let current =
        parse_definition(&with_version(&CURRENT_SCHEMA_VERSION.to_string())).expect("current definition");
    assert_eq!(migrated, current);
    assert_eq!(migrated.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(migrated.design.is_none());
}

#[test]
fn missing_zero_and_non_integer_versions_are_rejected() {
    let text = machine_template_text().replacen("schema_version = 1\n", "", 1);
    assert_eq!(parse_definition(&text), Err(DefinitionIoError::SchemaVersionMissing));
    assert_eq!(parse_definition(&with_version("\"1\"")), Err(DefinitionIoError::SchemaVersionMissing));
    assert_eq!(parse_definition(&with_version("0")), Err(DefinitionIoError::SchemaVersionUnsupported(0)));
    assert_eq!(parse_definition(&with_version("-3")), Err(DefinitionIoError::SchemaVersionUnsupported(-3)));
}

#[test]
fn syntax_and_schema_errors_are_distinguished() {
    assert!(matches!(parse_definition("schema_version = = 1"), Err(DefinitionIoError::Syntax(_))));
    let unknown = format!("{}\nsurprise = true\n", machine_template_text());
    let Err(DefinitionIoError::Schema(message)) = parse_definition(&unknown) else {
        panic!("unknown field accepted")
    };
    assert!(message.contains("surprise"), "{message}");
    let nested = machine_template_text().replacen("hysteresis = 0.05", "hysteresis = 0.05\nbounce = 1", 1);
    assert!(matches!(parse_definition(&nested), Err(DefinitionIoError::Schema(_))));
    let missing = machine_template_text().replacen("name = \"Generic 3-axis mill 300 x 300\"\n", "", 1);
    assert!(matches!(parse_definition(&missing), Err(DefinitionIoError::Schema(_))));
}

#[test]
fn documented_defaults_apply() {
    let text = "schema_version = 1\nmachine_id = \"bare\"\nname = \"Bare\"\n[kinematics]\ntype = \"cartesian\"\n[tree]\nroot = \"frame\"\n\
                [[tree.links]]\nlink_id = \"frame\"\n[[inputs]]\ninput_id = \"x_min\"\npin = \"PD0\"\nactive_level = true\n\
                kind = { endstop = { endstop_id = \"x_min\" } }\n[[endstops]]\nendstop_id = \"x_min\"\naxis = \"x\"\nend = \"min\"\n\
                input = \"x_min\"\ntrigger_position = 0.0\n";
    let definition = parse_definition(text).expect("minimal definition parses");
    assert!(definition.description.is_empty() && definition.axes.is_empty() && definition.cameras.is_empty());
    assert!(definition.environment.floor);
    for (got, want) in definition.environment.light_direction.iter().zip([0.3, -0.5, -0.8]) {
        assert!((got - want).abs() < f64::EPSILON);
    }
    assert!(definition.power_on.assumed_firmware_zero && !definition.power_on.homed);
    let endstop = &definition.endstops[0];
    assert!((endstop.hysteresis - 0.05).abs() < 1e-12);
    assert_eq!(endstop.position_basis, EndstopBasis::Axis);
    let input: &InputDefinition = &definition.inputs[0];
    assert_eq!((input.latency_us, input.latency_us()), (None, InputDefinition::ENDSTOP_LATENCY_US));
}

#[test]
fn save_then_load_returns_the_same_definition() {
    let dir = std::env::temp_dir().join(format!("sb-def-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    let path = dir.join("mill_3axis_300.toml");
    let definition = mill();
    save_definition(&path, &definition).expect("save");
    assert_eq!(load_definition(&path).expect("load"), definition);
    assert_eq!(std::fs::read_to_string(&path).expect("read back"), to_toml(&definition).expect("serialize"));
    assert!(matches!(load_definition(&dir.join("absent.toml")), Err(DefinitionIoError::File(_))));
    std::fs::remove_dir_all(&dir).expect("cleanup");
}
