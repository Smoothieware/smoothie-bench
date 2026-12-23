//! Definition findings and the code table of spec 03 3.14 (the only codes `validate` may emit).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Severity of a definition finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    /// Blocks use of the definition.
    Error,
    /// Allows use.
    Warning,
    /// Informational.
    Info,
}

/// One problem found in a machine definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DefinitionFinding {
    /// Stable code from spec 03 3.14 (`def.pin_conflict`).
    pub code: String,
    /// Severity of the code.
    pub severity: FindingSeverity,
    /// JSON-pointer-like path into the definition (`/axes/2/max`).
    pub path: String,
    /// Human-readable explanation.
    pub message: String,
    /// What to change, when obvious.
    pub suggestion: Option<String>,
}

impl DefinitionFinding {
    /// A finding with the severity the code table assigns.
    #[must_use]
    pub fn new(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            severity: severity_of(code),
            path: path.into(),
            message: message.into(),
            suggestion: None,
        }
    }

    /// Adds a suggestion.
    #[must_use]
    pub fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }

    /// Whether the finding blocks use.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity == FindingSeverity::Error
    }
}

/// The findings of a definition, split by whether they block storing it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DefinitionValidation {
    /// Blocking findings.
    pub errors: Vec<DefinitionFinding>,
    /// Warnings and notes.
    pub warnings: Vec<DefinitionFinding>,
}

impl DefinitionValidation {
    /// Splits `findings`.
    #[must_use]
    pub fn new(findings: Vec<DefinitionFinding>) -> Self {
        let (errors, warnings) = findings.into_iter().partition(DefinitionFinding::is_error);
        Self { errors, warnings }
    }
}

/// Severity of a code from the table; unknown codes (never emitted) count as errors.
#[must_use]
pub fn severity_of(code: &str) -> FindingSeverity {
    ALL_DEFINITION_CODES.iter().find(|(known, _)| *known == code).map_or(FindingSeverity::Error, |(_, s)| *s)
}

macro_rules! definition_codes {
    ($( $ident:ident = $code:literal, $severity:ident; )*) => {
        $( #[doc = $code] pub const $ident: &str = $code; )*
        /// Every definition finding code with its severity (spec 03 3.14).
        pub const ALL_DEFINITION_CODES: &[(&str, FindingSeverity)] = &[ $( ($code, FindingSeverity::$severity) ),* ];
    };
}

definition_codes! {
    DEF_DUPLICATE_ID = "def.duplicate_id", Error;
    DEF_UNKNOWN_REFERENCE = "def.unknown_reference", Error;
    DEF_TREE_CYCLE = "def.tree_cycle", Error;
    DEF_ORPHAN_LINK = "def.orphan_link", Error;
    DEF_MATRIX_SINGULAR = "def.matrix_singular", Error;
    DEF_LIMIT_ORDER = "def.limit_order", Error;
    DEF_ACTUATOR_UNBOUND = "def.actuator_unbound", Warning;
    DEF_PIN_CONFLICT = "def.pin_conflict", Error;
    DEF_PIN_SYNTAX = "def.pin_syntax", Error;
    DEF_UNKNOWN_BOARD = "def.unknown_board", Error;
    DEF_BOARD_AMBIGUOUS = "def.board_ambiguous", Error;
    DEF_PIN_BOARD_SPLIT = "def.pin_board_split", Error;
    DEF_INPUT_UNREFERENCED = "def.input_unreferenced", Warning;
    DEF_THERMAL_PARAMS = "def.thermal_params", Error;
    DEF_EXTRUDER_PARAMS = "def.extruder_params", Error;
    DEF_CHANGER_PARAMS = "def.changer_params", Error;
    DEF_GRIPPER_PARAMS = "def.gripper_params", Error;
    DEF_MILLING_PARAMS = "def.milling_params", Error;
    DEF_PLOT_SHEET = "def.plot_sheet", Error;
    DEF_CAMERA_INVALID = "def.camera_invalid", Error;
    DEF_NO_FIRMWARE_SOLUTION = "def.no_firmware_solution", Warning;
    DEF_TOOL_MOUNT_MISSING = "def.tool_mount_missing", Error;
    DEF_MESH_MISSING = "def.mesh_missing", Warning;
    DEF_KINEMATICS_GEOMETRY = "def.kinematics_geometry", Error;
    DEF_STEPS_PER_UNIT_MISSING = "def.steps_per_unit_missing", Warning;
    DEF_FIVE_AXIS_UNBALANCED = "def.five_axis_unbalanced", Warning;
    DEF_SCHEMA_VERSION = "def.schema_version", Error;
    DEF_DESIGN_INVALID = "def.design_invalid", Error;
    DEF_HEAD_WITHOUT_DEVICE = "def.head_without_device", Warning;
}
