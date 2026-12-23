//! Compatibility checker core (spec 08 8.7, 8.9): compares a `MachineDefinition` with the files and `Declare`
//! records of each of its boards. A pure function: deterministic, order-independent, findings sorted by
//! `(severity, board_id, code, subject)`.
//!
//! Rules: spec 08 8.9. `CFG_I004` is added by the server, which knows the previous check. Not raised yet: `CFG_I005`
//! has no subject (the definition has no custom peripheral kind).
pub mod api;
mod peripherals;
pub mod proposal;
mod resolve;
mod rules;
mod snippets;
mod warnings;

pub use resolve::{resolve_board, Origin, ResolvedActuator, ResolvedBoard, Sourced};

use crate::definition::MachineDefinition;
use crate::finding::FindingSeverity;
use crate::smoothie::{hex, ConfigDocument, ConfigEdit, SimulationDocument};
use bench_types::{BoardId, MachineId};
use serde::Serialize;
use ts_rs::TS;

/// One actuator as the running firmware declared it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeclaredActuator {
    /// Actuator index.
    pub index: u8,
    /// Steps per mm in effect.
    pub steps_per_mm: f64,
}

/// What the running firmware declared (spec 02 `Declare` records), as far as the checker needs it.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Declarations {
    /// Declared actuators.
    pub actuators: Vec<DeclaredActuator>,
}

/// Hashes of the files the firmware booted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BootedHashes {
    /// `config.ini` (`None`: absent at boot).
    pub config: Option<[u8; 32]>,
    /// `simulation.ini` (`None`: absent at boot).
    pub simulation: Option<[u8; 32]>,
}

/// The board's `config.ini` as read.
#[derive(Debug, Clone, Copy)]
pub enum ConfigInput<'a> {
    /// Parsed.
    Present(&'a ConfigDocument),
    /// The file does not exist.
    Missing,
    /// The file exists but cannot be read (message).
    Unreadable(&'a str),
}

/// Everything the checker reads for one board.
#[derive(Debug, Clone, Copy)]
pub struct BoardInputs<'a> {
    /// The board.
    pub board_id: &'a BoardId,
    /// `config.ini`.
    pub config: ConfigInput<'a>,
    /// The SD folder is empty (first start generates the files, so a missing `config.ini` is not an error).
    pub card_empty: bool,
    /// `simulation.ini` (`None`: absent).
    pub simulation: Option<&'a SimulationDocument>,
    /// `config-override` text (`None`: absent).
    pub config_override: Option<&'a str>,
    /// `Declare` records of the running firmware (`None`: stopped or starting).
    pub declared: Option<&'a Declarations>,
    /// Hashes the firmware booted with (`None`: not running).
    pub booted_hashes: Option<BootedHashes>,
}

/// What a finding is about; `kind` and `id` form the stable part of `finding_id`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum Subject {
    /// An axis.
    Axis {
        /// Axis letter.
        id: String,
    },
    /// A firmware actuator.
    Actuator {
        /// Index.
        id: u8,
    },
    /// A peripheral.
    Peripheral {
        /// `peripheral_id`.
        id: String,
    },
    /// A pin.
    Pin {
        /// Pin identity.
        id: String,
    },
    /// The kinematics.
    Kinematics,
    /// A `config.ini` key.
    ConfigKey {
        /// Section.
        section: String,
        /// Instance, for instanced sections.
        instance: Option<String>,
        /// Key.
        key: String,
    },
    /// A firmware module.
    Module {
        /// Module name (`dro.x`).
        id: String,
    },
    /// A thermal binding.
    Thermal {
        /// Heater `config_name`.
        id: String,
    },
    /// A board file.
    File {
        /// File name.
        id: String,
    },
}

impl Subject {
    /// `subject_kind:subject_id` of the finding id.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Axis { id } => format!("axis:{id}"),
            Self::Actuator { id } => format!("actuator:{id}"),
            Self::Peripheral { id } => format!("peripheral:{id}"),
            Self::Pin { id } => format!("pin:{id}"),
            Self::Kinematics => "kinematics:arm_solution".to_owned(),
            Self::ConfigKey { section, instance, key } => match instance {
                Some(instance) => format!("config_key:{section}.{instance}.{key}"),
                None => format!("config_key:{section}.{key}"),
            },
            Self::Module { id } => format!("module:{id}"),
            Self::Thermal { id } => format!("thermal:{id}"),
            Self::File { id } => format!("file:{id}"),
        }
    }
}

/// Where in a board file a finding points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ConfigLocation {
    /// `config.ini` or `simulation.ini`.
    pub file: &'static str,
    /// Section.
    pub section: Option<String>,
    /// Key.
    pub key: Option<String>,
    /// 1-based line.
    #[ts(type = "number | null")]
    pub line: Option<usize>,
}

/// A way to resolve a finding.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum Suggestion {
    /// Change the definition (JSON Merge Patch).
    EditDefinition {
        /// What it does.
        description: String,
        /// The patch.
        #[ts(type = "unknown")]
        patch: serde_json::Value,
    },
    /// Add a board module to the definition (JSON Merge Patch).
    AddPeripheral {
        /// What it does.
        description: String,
        /// The patch.
        #[ts(type = "unknown")]
        patch: serde_json::Value,
    },
    /// Edit `config.ini` (applied through spec 08 8.10 against `base_hash`).
    EditConfig {
        /// What it does.
        description: String,
        /// Hash of the file the edits were computed against (`None`: absent).
        base_hash: Option<String>,
        /// The edits.
        edits: Vec<ConfigEdit>,
    },
    /// Regenerate `simulation.ini` from the definition.
    RegenerateSimulationIni {
        /// Board.
        board_id: BoardId,
    },
    /// Generate `config.ini` from the definition (spec 08 8.12).
    GenerateConfig {
        /// Board.
        board_id: BoardId,
    },
    /// Remove a peripheral from the definition.
    RemovePeripheral {
        /// `peripheral_id`.
        id: String,
    },
    /// Restart the board so it boots the on-disk files.
    RestartBoard {
        /// Board.
        board_id: BoardId,
    },
}

/// One checker finding (spec 08 8.9).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Finding {
    /// `"{code}:{subject_kind}:{subject_id}"`, stable across re-checks.
    pub finding_id: String,
    /// Rule code.
    pub code: &'static str,
    /// Severity.
    pub severity: FindingSeverity,
    /// Board (`None` only for definition-only findings).
    pub board_id: Option<BoardId>,
    /// Short title.
    pub title: String,
    /// Explanation.
    pub message: String,
    /// Subject.
    pub subject: Subject,
    /// Location in a board file.
    pub config_location: Option<ConfigLocation>,
    /// Suggestions.
    pub suggestions: Vec<Suggestion>,
    /// Warnings only.
    pub acknowledgeable: bool,
    /// Set by the caller from stored acknowledgements.
    pub acknowledged: bool,
}

/// Per-board state of a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardCheckState {
    /// Board.
    pub board_id: BoardId,
    /// sha256 of `config.ini` (hex), when present.
    pub config_hash: Option<String>,
    /// sha256 of `simulation.ini` (hex), when present.
    pub simulation_hash: Option<String>,
    /// The on-disk files differ from those the firmware booted with.
    pub restart_pending: bool,
    /// A finding blocks the board start (`CFG_M*`, `CFG_E017`, `CFG_E018`, `CFG_E019`, `CFG_E021`).
    pub start_blocked: bool,
}

/// Finding counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[ts(rename = "CompatibilitySummary")]
pub struct Summary {
    /// Errors.
    #[ts(type = "number")]
    pub errors: usize,
    /// Warnings.
    #[ts(type = "number")]
    pub warnings: usize,
    /// Infos.
    #[ts(type = "number")]
    pub infos: usize,
}

/// The checker's result.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CompatibilityReport {
    /// Machine.
    pub machine_id: MachineId,
    /// Per-board state.
    pub boards: Vec<BoardCheckState>,
    /// Sorted findings.
    pub findings: Vec<Finding>,
    /// Counts.
    pub summary: Summary,
}

impl CompatibilityReport {
    /// Findings with `code`.
    pub fn with_code<'a>(&'a self, code: &'a str) -> impl Iterator<Item = &'a Finding> + 'a {
        self.findings.iter().filter(move |f| f.code == code)
    }
}

/// Codes whose findings block the board start.
pub const START_BLOCKING: &[&str] = &["CFG_E017", "CFG_E018", "CFG_E019", "CFG_E021"];

fn severity_rank(severity: FindingSeverity) -> u8 {
    match severity {
        FindingSeverity::Error => 0,
        FindingSeverity::Warning => 1,
        FindingSeverity::Info => 2,
    }
}

impl CompatibilityReport {
    /// Adds `CFG_I004`: `file` of `board` changed on disk since the previous check.
    pub fn add_file_changed(&mut self, board: &BoardId, file: &str) {
        let subject = Subject::File { id: file.to_owned() };
        self.findings.push(Finding {
            finding_id: format!("CFG_I004:{}", subject.key()),
            code: "CFG_I004",
            severity: FindingSeverity::Info,
            board_id: Some(board.clone()),
            title: "File changed on disk".into(),
            message: format!("{file} changed on disk since the last check"),
            subject,
            config_location: None,
            suggestions: Vec::new(),
            acknowledgeable: false,
            acknowledged: false,
        });
        self.summary.infos += 1;
    }
}

/// Checks `definition` against each board in `boards`.
#[must_use]
pub fn check_compatibility(
    definition: &MachineDefinition,
    boards: &[BoardInputs<'_>],
) -> CompatibilityReport {
    let mut findings = Vec::new();
    let mut states = Vec::new();
    let mut ordered: Vec<&BoardInputs<'_>> = boards.iter().collect();
    ordered.sort_by(|a, b| a.board_id.cmp(b.board_id));
    for inputs in ordered {
        // The pin and module rules describe SmoothieV2 `config.ini`; a Makera firmware carries its own defaults.
        let board_findings = match definition.controller.makera_model() {
            Some(_) => Vec::new(),
            None => rules::check_board(definition, inputs),
        };
        let config_hash = match inputs.config {
            ConfigInput::Present(document) => Some(document.source_hash),
            _ => None,
        };
        let simulation_hash = inputs.simulation.map(|s| s.source_hash);
        let restart_pending = inputs
            .booted_hashes
            .is_some_and(|booted| booted.config != config_hash || booted.simulation != simulation_hash);
        let start_blocked =
            board_findings.iter().any(|f| f.code.starts_with("CFG_M") || START_BLOCKING.contains(&f.code));
        states.push(BoardCheckState {
            board_id: inputs.board_id.clone(),
            config_hash: config_hash.as_ref().map(hex),
            simulation_hash: simulation_hash.as_ref().map(hex),
            restart_pending,
            start_blocked,
        });
        findings.extend(board_findings);
    }
    findings.sort_by(|a, b| {
        (severity_rank(a.severity), &a.board_id, a.code, &a.subject, &a.finding_id).cmp(&(
            severity_rank(b.severity),
            &b.board_id,
            b.code,
            &b.subject,
            &b.finding_id,
        ))
    });
    findings.dedup_by(|a, b| a.finding_id == b.finding_id && a.board_id == b.board_id);
    let mut summary = Summary::default();
    for finding in &findings {
        match finding.severity {
            FindingSeverity::Error => summary.errors += 1,
            FindingSeverity::Warning => summary.warnings += 1,
            FindingSeverity::Info => summary.infos += 1,
        }
    }
    CompatibilityReport { machine_id: definition.machine_id.clone(), boards: states, findings, summary }
}
