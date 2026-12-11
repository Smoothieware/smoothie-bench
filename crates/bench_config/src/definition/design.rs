//! Saved answers for the guided machine editor. The simulator uses the generated definition fields.
use super::{HomeDirection, PinRef, ProcessKind, Transform};
use bench_types::{workpiece::WorkpieceCreate, BoardId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// Version of the persisted answer format.
pub const DESIGN_VERSION: u32 = 1;

macro_rules! answer_struct {
    ($(#[$meta:meta])* pub struct $name:ident { $($fields:tt)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(deny_unknown_fields)]
        #[ts(export, export_to = "../../../shared-types/generated/")]
        #[allow(missing_docs)]
        pub struct $name { $($fields)* }
    };
}

answer_struct! {
    /// Answers, editor progress and provenance from one wizard design.
    pub struct MachineDesign {
        pub design_version: u32,
        pub catalogue_version: String,
        pub purpose: PurposeAnswers,
        #[serde(default)]
        pub tools: Vec<ToolChoice>,
        #[serde(default)]
        pub heads: Vec<HeadDesign>,
        pub architecture: Option<ArchitectureChoice>,
        pub frame_class: Option<FrameClass>,
        #[serde(default)]
        pub axes: Vec<AxisDesign>,
        #[serde(default)]
        pub accessories: Vec<AccessoryPlacement>,
        #[serde(default)]
        pub electronics: ElectronicsChoice,
        #[serde(default)]
        pub acknowledgements: Vec<Acknowledgement>,
        #[serde(default)]
        pub generated_fields: BTreeMap<String, String>,
        #[serde(default)]
        pub progress: WizardProgress,
        /// Stock to offer when the new machine first needs a workpiece.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub first_workpiece: Option<WorkpieceCreate>,
        /// Built-in tool-library id of the cutter mounted in the spindle when the machine is created.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub starting_tool: Option<String>,
    }
}

answer_struct! {
    /// The intended work and its constraints.
    pub struct PurposeAnswers {
        #[serde(default)]
        pub processes: Vec<ProcessKind>,
        #[serde(default)]
        pub materials: Vec<String>,
        pub part_size_mm: [f64; 3],
        pub part_mass_kg: f64,
        pub tolerance_mm: f64,
        pub priority: DesignPriority,
        pub footprint_limit_mm: Option<[f64; 3]>,
        pub mains_power_w: Option<f64>,
        pub enclosed: Option<bool>,
    }
}

answer_struct! {
    /// One configured instance of a catalogue tool.
    pub struct ToolChoice {
        pub tool_instance_id: String,
        pub catalogue_id: String,
        #[serde(default)]
        pub params: BTreeMap<String, DesignParamValue>,
        pub mounting: ToolMounting,
    }
}

answer_struct! {
    /// A named head, including its plate and tool adjustments.
    pub struct HeadDesign {
        pub head_id: String,
        pub plate: PlateDesign,
        #[serde(default)]
        pub placements: Vec<ToolPlacement>,
        #[serde(default)]
        pub heights: Vec<ToolHeight>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub delta_linkage: Option<DeltaHeadLinkage>,
    }
}

answer_struct! {
    /// Measured or supplier-specified linkage dimensions for a triangular delta head.
    pub struct DeltaHeadLinkage {
        pub rod_diameter_mm: Option<f64>,
        pub hinge_spacing_mm: Option<f64>,
        pub rod_area_mm2: Option<f64>,
        pub rod_modulus_gpa: Option<f64>,
    }
}

answer_struct! {
    /// The blank from which a head plate is built.
    pub struct PlateDesign {
        pub shape: PlateShape,
        pub thickness_mm: f64,
        pub material: String,
        pub auto_trim: bool,
    }
}

answer_struct! {
    /// An in-plane tool placement.
    pub struct ToolPlacement {
        pub tool_instance_id: String,
        pub position_mm: [f64; 2],
        pub rotation_deg: f64,
        pub side: PlateSide,
    }
}

answer_struct! {
    /// A tool's offset from the plate in the tool-axis direction.
    pub struct ToolHeight {
        pub tool_instance_id: String,
        pub offset_mm: f64,
        pub forced: bool,
        pub lifter: Option<String>,
    }
}

answer_struct! {
    /// Selected machine architecture and its parameters.
    pub struct ArchitectureChoice {
        pub catalogue_id: String,
        #[serde(default)]
        pub params: BTreeMap<String, DesignParamValue>,
    }
}

answer_struct! {
    /// The motion components and settings for one axis group.
    pub struct AxisDesign {
        pub axis_group: String,
        pub drive: ComponentChoice,
        pub guide: ComponentChoice,
        pub motor: ComponentChoice,
        pub motor_count: u8,
        pub reduction: f64,
        pub microsteps: u16,
        pub travel_mm: f64,
        pub endstop_min: EndstopChoice,
        pub endstop_max: EndstopChoice,
        pub homing: HomeDirection,
        pub brake: bool,
        pub counterbalance: Option<ComponentChoice>,
        pub encoder: bool,
    }
}

answer_struct! {
    /// A configured drive, guide, motor or counterbalance.
    pub struct ComponentChoice {
        pub catalogue_id: String,
        #[serde(default)]
        pub params: BTreeMap<String, DesignParamValue>,
    }
}

answer_struct! {
    /// A fixed accessory on a link in the generated tree.
    pub struct AccessoryPlacement {
        pub instance_id: String,
        pub catalogue_id: String,
        pub parent_link: String,
        pub transform: Transform,
        #[serde(default)]
        pub params: BTreeMap<String, DesignParamValue>,
    }
}

answer_struct! {
    /// Board and per-device wiring choices.
    pub struct ElectronicsChoice {
        #[serde(default)]
        pub board_ids: Vec<BoardId>,
        #[serde(default)]
        pub pin_assignments: BTreeMap<String, PinRef>,
        pub auto_assign: bool,
    }
}

impl Default for ElectronicsChoice {
    fn default() -> Self {
        Self { board_ids: Vec::new(), pin_assignments: BTreeMap::new(), auto_assign: true }
    }
}

answer_struct! {
    /// An explicit decision to force an advice finding for the recorded inputs.
    pub struct Acknowledgement {
        pub finding_id: String,
        pub code: String,
        pub subject_hash: String,
        /// Canonical JSON of the input baseline. Older acknowledgements carry only the hash.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub subject_inputs: Option<String>,
        pub forced_at: String,
        pub note: Option<String>,
    }
}

answer_struct! {
    #[derive(Default)]
    /// The last visited step and completed step ids, as stored by the editor.
    pub struct WizardProgress {
        #[serde(default)]
        pub current_step: String,
        #[serde(default)]
        pub completed_steps: Vec<String>,
    }
}

macro_rules! answer_enum {
    ($(#[$meta:meta])* pub enum $name:ident { $($variants:tt)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(rename_all = "snake_case")]
        #[ts(export, export_to = "../../../shared-types/generated/")]
        #[allow(missing_docs)]
        pub enum $name { $($variants)* }
    };
}

answer_enum! {
    /// The user's design preference.
    pub enum DesignPriority { Speed, Balanced, Rigidity }
}

answer_enum! {
    /// The selected structural class.
    pub enum FrameClass { Light, Medium, Heavy }
}

answer_enum! {
    /// Where the tool lives.
    pub enum ToolMounting {
        Head { head_id: String },
        Changer { changer_id: String, slot: u16 },
        Stationary,
    }
}

answer_enum! {
    /// The starting plate outline before trimming.
    pub enum PlateShape {
        Rectangle { width: f64, depth: f64 },
        DeltaTriangle { side: f64 },
        RoundEnd { radius: f64 },
        Coupler,
    }
}

answer_enum! {
    /// The face on which the tool is placed.
    pub enum PlateSide { Front, Inside }
}

answer_enum! {
    /// The switch technology at one end of an axis.
    pub enum EndstopChoice { None, Mechanical, Optical, Inductive }
}

/// A typed catalogue answer, in the unit of its parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum DesignParamValue {
    /// A finite numeric value.
    Number(f64),
    /// A selection or text value.
    Text(String),
    /// A toggle.
    Boolean(bool),
}
