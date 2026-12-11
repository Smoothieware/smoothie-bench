//! Bodies of the board file and compatibility routes (spec 06 sections 6.6.5 and 6.6.6) that carry checker
//! types.
use super::CompatibilityReport;
use crate::definition::MachineDefinition;
use crate::finding::DefinitionFinding;
use crate::smoothie::ConfigEdit;
use bench_types::api::FileDiagnostic;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `PUT /boards/{id}/config` and `.../simulation_ini`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardFileWrite {
    /// The new text.
    pub text: String,
    /// Etag of the file the text was made from (`null`: the file did not exist).
    pub base_etag: Option<String>,
}

/// Answer of a board file write or restore.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardFileWritten {
    /// Etag of the written file.
    pub etag: String,
    /// The board must restart to load it.
    pub is_restart_required: bool,
    /// Parser diagnostics (`config.ini`).
    pub diagnostics: Vec<FileDiagnostic>,
    /// Module-support policy issues (`config.ini`).
    pub module_policy: Vec<FileDiagnostic>,
    /// The check against the files now on disk.
    pub compatibility: CompatibilityReport,
}

/// `POST /boards/{id}/config/generate` and `.../simulation_ini/generate`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct GenerateRequest {
    /// An unsaved definition (`null`: the board's stored machine).
    #[serde(default)]
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
    /// `minimal` (default).
    #[serde(default)]
    pub variant: Option<String>,
    /// With `?write=true`: etag of the file being replaced.
    #[serde(default)]
    pub base_etag: Option<String>,
}

/// Answer of a generate call.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct GeneratedFile {
    /// The generated text.
    pub text: String,
    /// Unified diff from the file on disk.
    pub unified_diff_against_current: String,
    /// The write, when `?write=true`.
    pub written: Option<BoardFileWritten>,
}

/// One bench-made backup.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BackupEntry {
    /// `config.ini` or `simulation.ini`.
    pub file: String,
    /// Backup file name.
    pub name: String,
    /// Size in bytes.
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// RFC 3339 UTC modification time.
    pub created_at: String,
}

/// `POST /boards/{id}/config/restore`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct RestoreRequest {
    /// Backup file name.
    pub name: String,
    /// Etag of the file being replaced.
    pub base_etag: Option<String>,
}

/// `POST /boards/{id}/compatibility/check`: unsaved inputs replace the stored ones.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CheckRequest {
    /// An unsaved definition.
    #[serde(default)]
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
    /// Unsaved `config.ini` text.
    #[serde(default)]
    pub config_text: Option<String>,
}

/// `POST /boards/{id}/compatibility/preview_fix` and `.../apply_fix`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FixRequest {
    /// The finding.
    pub finding_id: String,
    /// Which of its suggestions.
    pub suggestion_index: usize,
    /// Apply: etag of `config.ini` (or `simulation.ini` for its regeneration) the fix was previewed on.
    #[serde(default)]
    pub base_config_etag: Option<String>,
    /// Apply: definition revision the fix was previewed on.
    #[serde(default)]
    #[ts(type = "number | null")]
    pub base_definition_revision: Option<u64>,
    /// Pins the user chose for the proposal, keyed `section.key` as in its edits (spec 08 8.11).
    #[serde(default)]
    #[ts(optional)]
    pub choices: Option<std::collections::BTreeMap<String, String>>,
}

/// Answer of `POST /machines/validate`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ValidationReport {
    /// Blocking findings.
    pub errors: Vec<DefinitionFinding>,
    /// Warnings and notes.
    pub warnings: Vec<DefinitionFinding>,
    /// With `?board_id=`: the check against that board.
    pub compatibility: Option<CompatibilityReport>,
}

/// A proposed new board file.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ConfigProposal {
    /// `config.ini` or `simulation.ini`.
    pub file: String,
    /// Edits (empty for a whole generated file).
    pub edits: Vec<ConfigEdit>,
    /// Resulting text.
    pub text: String,
    /// Unified diff from the file on disk.
    pub unified_diff: String,
    /// Etag of the file on disk.
    pub base_etag: Option<String>,
}

/// What applying a suggestion would do.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FixPreview {
    /// The board file change.
    pub config_proposal: Option<ConfigProposal>,
    /// JSON Merge Patch of the definition.
    #[ts(type = "unknown")]
    pub definition_patch: Option<serde_json::Value>,
    /// The definition after the patch.
    #[ts(type = "unknown")]
    pub definition: Option<MachineDefinition>,
}

/// Answer of an applied fix.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FixApplied {
    /// Board files written.
    pub written: Vec<String>,
    /// New definition revision, when the definition changed.
    #[ts(type = "number | null")]
    pub definition_revision: Option<u64>,
    /// The board must restart to load the files.
    pub is_restart_required: bool,
    /// The check after the fix.
    pub report: CompatibilityReport,
}

/// Body of `POST /boards/{id}/config/diff` (an unsaved definition is allowed).
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DiffRequest {
    /// The working copy (`None`: the stored definition).
    #[serde(default)]
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
}

/// What one hunk does to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum SectionHunkKind {
    /// Keys the file lacks.
    Add,
    /// Keys commented out.
    Remove,
    /// Keys given another value.
    Change,
}

/// The lines of one section that change in one way.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SectionHunk {
    /// Section.
    pub section: String,
    /// Kind.
    pub kind: SectionHunkKind,
    /// `key = value` lines (the removed key for a removal).
    pub lines: Vec<String>,
}

/// The current `config.ini` against the one every suggested fix would give.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ConfigComparison {
    /// The file on the card (empty when absent).
    pub current_text: String,
    /// The file with every suggested config edit applied.
    pub required_text: String,
    /// Unified diff.
    pub unified_diff: String,
    /// Changes by section.
    pub hunks: Vec<SectionHunk>,
}

/// Body of `POST /boards/{id}/compatibility/acknowledge`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct AcknowledgeRequest {
    /// Warning codes.
    pub codes: Vec<String>,
}

/// One live session board's compatibility report.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionBoardCompatibility {
    /// Owning board id.
    pub board_id: String,
    /// The board's current findings.
    pub report: CompatibilityReport,
}

/// Compatibility of the boards configured for a session.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SessionCompatibility {
    /// One report per board.
    pub items: Vec<SessionBoardCompatibility>,
}

/// Body of `POST /machines/from_config`: exactly one of `board_id` and `config_text`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FromConfigRequest {
    /// Import the `config.ini` on this board's card.
    #[serde(default)]
    pub board_id: Option<String>,
    /// Import this text.
    #[serde(default)]
    pub config_text: Option<String>,
    /// Machine name (default `Imported machine`).
    #[serde(default)]
    pub name: Option<String>,
}
