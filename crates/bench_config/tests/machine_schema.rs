//! Every described field exists in some built-in machine, so no path is stale.
use bench_config::machine_schema::machine_schema;
use bench_config::MACHINE_TEMPLATES;
use serde_json::Value;

fn exists(value: &Value, parts: &[&str]) -> bool {
    match parts.split_first() {
        None => true,
        Some((&"*", rest)) => value.as_array().is_some_and(|a| a.iter().any(|v| exists(v, rest))),
        // A tagged peripheral nests its fields under the variant name.
        Some((part, rest)) => match value.get(part) {
            Some(inner) => exists(inner, rest),
            None => value.as_object().is_some_and(|o| o.len() == 1 && o.values().any(|v| exists(v, parts))),
        },
    }
}

#[test]
fn every_path_exists_in_a_template() {
    let definitions: Vec<Value> =
        MACHINE_TEMPLATES.iter().map(|t| serde_json::to_value(t.definition().unwrap()).unwrap()).collect();
    let schema = machine_schema();
    let stale: Vec<&str> = schema
        .fields
        .iter()
        .filter(|f| {
            let parts: Vec<&str> = f.path.split('/').skip(1).collect();
            !definitions.iter().any(|d| exists(d, &parts))
        })
        .map(|f| f.path.as_str())
        .collect();
    assert!(stale.is_empty(), "{stale:?}");
}
