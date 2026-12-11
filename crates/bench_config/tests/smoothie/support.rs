//! Shared fixtures for the step-3.2b tests.
#![allow(dead_code)]
use bench_config::check::{BoardInputs, CompatibilityReport, ConfigInput};
use bench_config::smoothie::{ConfigDocument, SimulationDocument};
use bench_config::{machine_template, MachineDefinition};
use bench_types::BoardId;
use std::path::PathBuf;

pub const CONFIG_3D: &[u8] = include_bytes!("../fixtures/samples/config-3d.ini");
pub const CONFIG_CNC: &[u8] = include_bytes!("../fixtures/samples/config-cnc.ini");
pub const CONFIG_DELTA: &[u8] = include_bytes!("../fixtures/samples/config-delta.ini");
pub const MINIMAL: &[u8] = include_bytes!("../fixtures/samples/minimal.ini");
pub const SAMPLES: [(&str, &[u8]); 4] = [
    ("config-3d", CONFIG_3D),
    ("config-cnc", CONFIG_CNC),
    ("config-delta", CONFIG_DELTA),
    ("minimal", MINIMAL),
];

pub fn mill() -> MachineDefinition {
    machine_template("mill_3axis_300").unwrap().definition().unwrap()
}

pub fn corexy() -> MachineDefinition {
    machine_template("corexy_printer_250").unwrap().definition().unwrap()
}

pub fn board0() -> BoardId {
    BoardId::from_index(0)
}

/// A fresh scratch folder for one test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sb-3-2b-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Checks `definition` against board0 with the given files and no running firmware.
pub fn check_files(
    definition: &MachineDefinition,
    config: Option<&ConfigDocument>,
    simulation: Option<&SimulationDocument>,
) -> CompatibilityReport {
    let board = board0();
    let inputs = BoardInputs {
        board_id: &board,
        config: config.map_or(ConfigInput::Missing, ConfigInput::Present),
        card_empty: false,
        simulation,
        config_override: None,
        declared: None,
        booted_hashes: None,
    };
    bench_config::check::check_compatibility(definition, &[inputs])
}

/// Codes of errors and warnings (infos left out).
pub fn problems(report: &CompatibilityReport) -> Vec<String> {
    report
        .findings
        .iter()
        .filter(|f| f.severity != bench_config::FindingSeverity::Info)
        .map(|f| format!("{} {}", f.finding_id, f.message))
        .collect()
}

/// SplitMix64 (the workspace has no proptest).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn flip(&mut self) -> bool {
        self.next() & 1 == 1
    }

    /// Value in `low..high` with three decimals.
    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        let steps = ((high - low) * 1000.0) as u64;
        low + self.below(steps.max(1)) as f64 / 1000.0
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

/// Number of cases of a property test: `default`, or `BENCH_CONFIG_CASES` when set.
pub fn cases(default: u64) -> u64 {
    std::env::var("BENCH_CONFIG_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}
