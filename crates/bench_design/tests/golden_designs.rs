//! The example designs of plan 16.8 keep generating the reviewed machines of `tests/golden/`.
//! A deliberate generator change is reviewed by regenerating those files and reading their diff.
use bench_design::{evaluate_design, golden_designs, Catalogue};
use bench_types::MachineId;
use serde_json::{json, Value};

/// The first place where two values differ, with numbers allowed to differ by single-precision rounding.
fn difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    let differs = || Some(format!("{at}: now {a}, golden {b}"));
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) if (x - y).abs() <= 1e-6 * x.abs().max(1.0) => None,
            _ => differs(),
        },
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (x, y))| difference(x, y, &format!("{at}/{i}")))
        }
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => x.iter().find_map(|(key, x)| match y.get(key) {
            Some(y) => difference(x, y, &format!("{at}/{key}")),
            None => differs(),
        }),
        _ if a == b => None,
        _ => differs(),
    }
}

#[test]
fn every_example_design_matches_its_golden_machine() {
    let catalogue = Catalogue::built_in().unwrap();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let presets = golden_designs(&catalogue);
    assert_eq!(presets.len(), std::fs::read_dir(&folder).unwrap().count(), "one golden file per example");
    let mut differing = Vec::new();
    for preset in presets {
        let golden: Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join(format!("{}.json", preset.id))).unwrap())
                .unwrap();
        let id = golden["definition"]["machine_id"].as_str().unwrap_or("golden");
        let result = evaluate_design(&preset.request, MachineId::new(id), &catalogue);
        let mut codes: Vec<_> = result.findings.iter().map(|row| row.finding.finding_id.clone()).collect();
        codes.sort();
        let now = json!({"ready": result.ready, "codes": codes, "definition": result.definition_preview});
        if let Some(found) = difference(&now, &golden, "") {
            differing.push(format!("{}{found}", preset.id));
        }
    }
    assert!(differing.is_empty(), "designs that no longer match their golden file: {differing:#?}");
}
