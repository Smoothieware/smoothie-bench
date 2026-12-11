//! Part of `api`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// `GET /api/v1/machines/templates` item: a built-in machine template (read-only until the builder, M6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TemplateSummary {
    /// Template id.
    pub template_id: String,
    /// Display name.
    pub name: String,
    /// What the machine is.
    pub description: String,
    /// Kinematics family.
    pub kinematics: String,
    /// Axis letters in definition order.
    pub axes: Vec<String>,
    /// Processes the machine can run (`milling`, `extrusion`, ...).
    pub processes: Vec<String>,
    /// User tags (empty for built-in templates).
    pub tags: Vec<String>,
    /// Saved by the user.
    pub is_user: bool,
}

/// A diagnostic of `config.ini` or `simulation.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FileDiagnostic {
    /// Stable code.
    pub code: String,
    /// `error`, `warning` or `info`.
    pub severity: String,
    /// One-based line (0: whole file).
    pub line: u32,
    /// Explanation.
    pub message: String,
}

/// `GET /api/v1/boards/{id}/config` and `/simulation_ini` (spec 06 section 6.6.5, read only in M2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardFileView {
    /// File text.
    pub text: String,
    /// `sha256:<hex>`.
    pub etag: String,
    /// RFC 3339 UTC modification time.
    pub modified_at: String,
    /// Size in bytes.
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// Parser diagnostics.
    pub diagnostics: Vec<FileDiagnostic>,
    /// Module-support policy issues (`config.ini` only).
    pub module_policy: Vec<FileDiagnostic>,
    /// False when the file changed after the running firmware started (true when no boot record exists).
    pub is_loaded_by_firmware: bool,
}

/// `POST /machines/from_template`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FromTemplateRequest {
    /// Built-in template.
    pub template_id: String,
    /// Display name of the new machine.
    pub name: String,
    /// Id; derived from the name when absent.
    #[serde(default)]
    pub id: Option<String>,
    /// Also create the machine's board with its generated card files (default true, spec 08 8.13).
    #[serde(default = "yes")]
    pub create_board: bool,
}

pub(super) const fn yes() -> bool {
    true
}

/// `POST /machines/{id}/duplicate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct DuplicateRequest {
    /// Display name of the copy.
    pub name: String,
    /// Id; derived from the name when absent.
    #[serde(default)]
    pub id: Option<String>,
}

/// `POST /machines/{id}/save_as_template`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SaveAsTemplateRequest {
    /// Id of the new template.
    pub template_id: String,
    /// Display name.
    pub name: String,
    /// Tags.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// What a board's `config.ini` uses a pin for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PinUseView {
    /// Section, with the instance (`switch spindle`).
    pub section: String,
    /// Key.
    pub key: String,
}

/// One pin of the Prime board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PinCatalogEntry {
    /// Name to write in `config.ini`.
    pub name: String,
    /// GPIO behind a PWM or ADC channel.
    pub gpio: Option<String>,
    /// Function or header position.
    pub function: String,
    /// `gpio`, `pwm` or `adc`.
    pub capability: String,
    /// Uses in the board's `config.ini`.
    pub uses: Vec<PinUseView>,
}

/// `GET /machines/pin_catalog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PinCatalog {
    /// Board whose uses are listed.
    pub board_id: Option<String>,
    /// Pins in catalogue order.
    pub pins: Vec<PinCatalogEntry>,
}
