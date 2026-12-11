//! Bodies of the machine builder routes (spec 06 section 6.12): slot layout, meshes and import.
use crate::definition::{HeaterKind, ThermalModelParameters};
use crate::definition::{MachineDefinition, ToolChangerKind};
use crate::finding::DefinitionFinding;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Body of `POST /machines/suggest_slot_layout`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SlotLayoutRequest {
    /// The (unsaved) machine.
    pub definition: MachineDefinition,
    /// Changer mechanism.
    pub changer_kind: ToolChangerKind,
    /// Slots wanted, 1 to 64.
    pub slot_count: u32,
}

/// One proposed slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SlotProposal {
    /// Position in the machine frame, mm.
    pub position_mm: [f64; 3],
    /// Orientation, degrees about X, Y and Z.
    pub orientation_deg: [f64; 3],
}

/// Answer of `POST /machines/suggest_slot_layout`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SlotLayout {
    /// Proposed slots in order.
    pub slots: Vec<SlotProposal>,
    /// What the user should check.
    pub warnings: Vec<String>,
}

/// Answer of `POST /machines/{id}/meshes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MeshUpload {
    /// Id of the stored mesh.
    pub mesh_id: String,
    /// `mesh_file` path a definition refers to it by.
    pub path: String,
}

/// What an import found already present and left untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    /// A tool id.
    Tool,
    /// A material name.
    Material,
    /// A mesh path.
    Mesh,
}

/// One imported or colliding entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ImportEntry {
    /// What it is.
    pub kind: ImportKind,
    /// Its id, name or path.
    pub id: String,
}

/// Answer of `POST /machines/import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineImport {
    /// The machine created.
    pub machine_id: String,
    /// Library entries and meshes created.
    pub created: Vec<ImportEntry>,
    /// Entries that exist already with other content; the existing ones were kept.
    pub collisions: Vec<ImportEntry>,
}

/// Answer of `POST /machines/import/preview`: what an import would do; nothing is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ImportPreview {
    /// Machine id the file holds, or the one asked for.
    pub machine_id: String,
    /// Display name.
    pub name: String,
    /// A machine with this id exists: import under another id, or replace it.
    pub exists: bool,
    /// Error findings; an import is refused while there is any.
    pub errors: Vec<DefinitionFinding>,
    /// Warning findings.
    pub warnings: Vec<DefinitionFinding>,
    /// Tools, materials and meshes the file carries.
    pub carried: Vec<ImportEntry>,
}

/// One builder form field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FieldSchema {
    /// JSON pointer into a `MachineDefinition`; `*` stands for any array index.
    pub path: String,
    /// Unit shown beside the field.
    pub unit: Option<String>,
    /// Smallest accepted value.
    pub minimum: Option<f64>,
    /// Whether `minimum` itself is refused.
    pub is_minimum_exclusive: bool,
    /// Value used when the field is absent.
    #[ts(type = "unknown")]
    pub default: Option<serde_json::Value>,
    /// What the field means.
    pub help: String,
}

/// Bench defaults of one heater kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct HeaterDefaults {
    /// The kind.
    pub kind: HeaterKind,
    /// Its thermal model.
    pub thermal: ThermalModelParameters,
}

/// Answer of `GET /machines/schema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineSchema {
    /// Described fields.
    pub fields: Vec<FieldSchema>,
    /// The thermal model a new heater of each kind starts with.
    pub heater_defaults: Vec<HeaterDefaults>,
}
