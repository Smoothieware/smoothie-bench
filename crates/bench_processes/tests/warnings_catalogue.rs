//! Plan 05 PR-22: every catalogued process warning is named by a test somewhere in the workspace, so a new
//! code without a test fails here.
use bench_processes::warnings::{FDM_CODES, LASER_CODES, MILL_CODES, PLOT_CODES};
use bench_types::warning::ALL_WARNING_CODES;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PREFIXES: [&str; 7] = ["MILL_", "FDM_", "LASER_", "PLOT_", "PNP_", "ATC_", "PROBE_"];

fn sources(dir: &Path, inside_tests: bool, out: &mut String) {
    for entry in std::fs::read_dir(dir).expect("readable source tree") {
        let path: PathBuf = entry.expect("entry").path();
        if path.is_dir() {
            sources(&path, inside_tests || path.ends_with("tests"), out);
        } else if inside_tests
            && path.extension().is_some_and(|e| e == "rs")
            && !path.ends_with(file!().rsplit('/').next().unwrap_or_default())
        {
            out.push_str(&std::fs::read_to_string(&path).expect("test source"));
        }
    }
}

/// Catalogued but never raised, with the reason in spec 05 (5.6.4: duty is constant within a segment).
const NEVER_RAISED: [&str; 1] = ["LASER_PWM_MISMATCH"];

/// The tool changer and pick-and-place codes have no table: they are the quoted literals the machine raises.
fn raised_literals(source: &str) -> impl Iterator<Item = &str> {
    source.split('"').filter(|word| {
        (word.starts_with("ATC_") || word.starts_with("PNP_"))
            && word.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            && !word.ends_with('_')
    })
}

#[test]
fn every_catalogued_process_warning_is_named_by_a_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut tests = String::new();
    sources(&root.join("crates"), false, &mut tests);
    let mut machine = String::new();
    sources(&root.join("crates/bench_machine/src"), true, &mut machine);
    let tables = [MILL_CODES, FDM_CODES, LASER_CODES, PLOT_CODES];
    let codes: BTreeSet<&str> = ALL_WARNING_CODES
        .iter()
        .map(|(code, _)| *code)
        .chain(tables.into_iter().flatten().map(|entry| entry.code))
        .chain(raised_literals(&machine))
        .filter(|code| PREFIXES.iter().any(|prefix| code.starts_with(prefix)))
        .filter(|code| !NEVER_RAISED.contains(code))
        .collect();
    assert!(codes.len() >= 50, "the catalogue is incomplete: {codes:?}");
    let missing: Vec<_> = codes.iter().filter(|code| !tests.contains(*code)).collect();
    assert!(missing.is_empty(), "catalogue codes no test names: {missing:?}");
}
