//! TOML round trips: templates and 256 seeded random definitions survive serialize then parse unchanged.
use super::support::{corexy, mill, random_definition};
use bench_config::{parse_definition, to_toml};

#[test]
fn templates_round_trip() {
    for definition in [mill(), corexy()] {
        let text = to_toml(&definition).expect("serialize");
        assert_eq!(parse_definition(&text).expect("parse back"), definition, "{text}");
    }
}

#[test]
fn random_definitions_round_trip() {
    for seed in 0..256_u64 {
        let definition = random_definition(seed);
        let text = to_toml(&definition).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        let back = parse_definition(&text).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{text}"));
        assert_eq!(back, definition, "seed {seed}\n{text}");
    }
}

#[test]
fn generator_reaches_every_peripheral_and_kinematics_variant() {
    let mut peripheral_types = std::collections::BTreeSet::new();
    let mut kinematics_types = std::collections::BTreeSet::new();
    for seed in 0..256_u64 {
        let text = to_toml(&random_definition(seed)).expect("serialize");
        let table: toml::Table = text.parse().expect("valid toml");
        if let Some(kind) = table["kinematics"].get("type").and_then(toml::Value::as_str) {
            kinematics_types.insert(kind.to_owned());
        }
        for peripheral in table.get("peripherals").and_then(toml::Value::as_array).into_iter().flatten() {
            peripheral_types.insert(peripheral["type"].as_str().expect("tagged").to_owned());
        }
    }
    assert_eq!(kinematics_types.len(), 8, "{kinematics_types:?}");
    assert_eq!(peripheral_types.len(), 11, "{peripheral_types:?}");
}
