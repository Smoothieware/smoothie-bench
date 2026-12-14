//! Data contract for wizard parts. Dimensions are millimetres, mass is kilograms and power is watts.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// Where a component appears in the wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueCategory {
    Tool,
    Attachment,
    Changer,
    Architecture,
    Drive,
    Guide,
    Motor,
    AxisExtra,
    Endstop,
    Accessory,
}

impl CatalogueCategory {
    pub(crate) const fn directory(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Attachment => "attachment",
            Self::Changer => "changer",
            Self::Architecture => "architecture",
            Self::Drive => "drive",
            Self::Guide => "guide",
            Self::Motor => "motor",
            Self::AxisExtra => "axis_extra",
            Self::Endstop => "endstop",
            Self::Accessory => "accessory",
        }
    }
}

/// The simulator behavior an entry currently has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueSupport {
    Simulated,
    Partial,
    VisualOnly,
    Rule,
    Planned,
}

/// Physical model available to the definition generator for this entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueMapping {
    Spindle,
    Extruder,
    Heater,
    Fan,
    Laser,
    Plotter,
    Gripper,
    Servo,
    Probe,
    ToolSetter,
    Camera,
    Changer,
    Workholding,
    Input,
    Relay,
    Feeder,
    Endstop,
    Unmodelled,
}

/// Entry parameter value. Numeric values are finite and use the parameter's unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(untagged)]
pub enum CatalogueValue {
    /// A measured or configured quantity.
    Number(f64),
    /// A selection or text value.
    Text(String),
    /// A setting that is on or off.
    Boolean(bool),
}

/// A generic, typed form field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueParameter {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub unit: String,
    pub default: CatalogueValue,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(default)]
    pub integral: bool,
    #[serde(default)]
    pub choices: Vec<CatalogueValue>,
    #[serde(default)]
    pub detailed: bool,
}

/// Named, validated parameter overrides for representative sizes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CataloguePreset {
    pub name: String,
    pub values: BTreeMap<String, CatalogueValue>,
    /// Reference figures that hold for this size only, such as the mass of one carriage block.
    #[serde(default)]
    pub properties: BTreeMap<String, CatalogueProperty>,
}

/// A constant or an affine expression of one numeric parameter. Restricted arithmetic keeps the
/// model deterministic and lets validation check the extrema over a parameter's allowed range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(untagged, deny_unknown_fields)]
pub enum CatalogueQuantity {
    /// Constant value in the field's units.
    Constant(f64),
    /// `param * scale + offset`.
    Parameter {
        /// Numeric parameter referenced by key.
        param: String,
        /// Multiplier (default one).
        #[serde(default = "one")]
        scale: f64,
        /// Offset (default zero).
        #[serde(default)]
        offset: f64,
    },
}

const fn one() -> f64 {
    1.0
}

/// Shapes supported by the existing simulator, renderer and viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
#[allow(missing_docs)]
pub enum CatalogueShape {
    Box { size: [CatalogueQuantity; 3] },
    Cylinder { radius: CatalogueQuantity, height: CatalogueQuantity },
    Sphere { radius: CatalogueQuantity },
}

/// Geometry in the component datum's frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[allow(missing_docs)]
pub struct CataloguePrimitive {
    #[serde(flatten)]
    pub geometry: CatalogueShape,
    pub center_mm: [CatalogueQuantity; 3],
    pub color: [f32; 4],
}

/// Geometry available independently of a mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueVisual {
    pub primitives: Vec<CataloguePrimitive>,
    pub mesh_asset: Option<String>,
}

/// Provenance and precision of a default or preview assumption.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueSource {
    pub reference: String,
    pub fields: Vec<String>,
    #[serde(default)]
    pub estimate: bool,
}

/// Pin capabilities understood by the SmoothieV2 pin allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CataloguePinCapability {
    Input,
    Output,
    Pwm,
    Adc,
}

/// Named connection a generator may assign to a compatible board pin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CataloguePin {
    pub role: String,
    pub capability: CataloguePinCapability,
}

/// Head connection and adjustable travel class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueHeight {
    Fixed,
    Slide,
    LifterCapable,
}

/// Mount style used to interpret plate outline and overhang.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CataloguePlateMount {
    ThroughPlate,
    FrontClamp,
    BoltPattern,
}

/// A working position relative to the head tool datum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[allow(missing_docs)]
pub enum CataloguePlane {
    Contact { offset_mm: CatalogueQuantity },
    Focus { offset_mm: CatalogueQuantity },
    Sense { offset_mm: CatalogueQuantity, range_mm: CatalogueQuantity },
    Stroke { offset_mm: CatalogueQuantity, travel_mm: CatalogueQuantity },
}

/// Head-tool layout data. Visual primitives marked for footprint or body are shared by all previews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueHead {
    pub footprint: Vec<u16>,
    pub body_profile: Vec<u16>,
    #[serde(default)]
    pub keep_out: Vec<CataloguePrimitive>,
    pub plate_mount: CataloguePlateMount,
    #[serde(default)]
    pub mount_holes_mm: Vec<[f64; 2]>,
    pub height: CatalogueHeight,
    pub adjustment_mm: Option<[f64; 2]>,
    #[serde(default)]
    pub planes: Vec<CataloguePlane>,
    pub working_standoff_mm: Option<CatalogueQuantity>,
    pub retract_travel_mm: Option<CatalogueQuantity>,
    pub contact_force_n: Option<f64>,
    pub torque_nm: Option<f64>,
    pub vibration_class: Option<String>,
    #[serde(default)]
    pub ambient_limits: Vec<String>,
}

/// What mass moves with a joint in this architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueMovingParty {
    Head,
    Part,
    Both,
    Structure,
}

/// A structural estimate for one frame class. A missing engineering value must remain unknown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueFrameClass {
    pub class: String,
    pub material: String,
    pub section_mm: [f64; 2],
    pub plate_thickness_mm: f64,
    pub guide_id: String,
    pub damping: String,
    pub reference_span_mm: Option<f64>,
    /// Two transverse estimates followed by the axial estimate, at `reference_span_mm`.
    pub stiffness_n_per_mm: Option<[f64; 3]>,
    pub moving_mass_kg_per_m: Option<f64>,
    pub travel_limit_mm: Option<f64>,
    pub cost_band: String,
}

impl CatalogueFrameClass {
    /// Scale the reference beam estimates to a different unsupported span.
    /// Transverse stiffness scales with the inverse cube of span and axial stiffness linearly.
    pub fn stiffness_at_span(&self, span_mm: f64) -> Option<[f64; 3]> {
        if !span_mm.is_finite() || span_mm <= 0.0 {
            return None;
        }
        let [first, second, axial] = self.stiffness_n_per_mm?;
        let ratio = self.reference_span_mm? / span_mm;
        let bending = ratio.powi(3);
        let scaled = [first * bending, second * bending, axial * ratio];
        scaled.iter().all(|value| value.is_finite() && *value > 0.0).then_some(scaled)
    }

    /// Estimate one moving beam's mass from its length and its section's linear mass.
    pub fn moving_beam_mass_kg(&self, length_mm: f64) -> Option<f64> {
        let mass = self.moving_mass_kg_per_m? * length_mm / 1000.0;
        (mass.is_finite() && mass > 0.0).then_some(mass)
    }
}

/// What is needed to choose and generate a machine topology.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueArchitecture {
    pub moving_axes: BTreeMap<String, CatalogueMovingParty>,
    pub firmware_solution: Option<String>,
    pub firmware_finding: Option<String>,
    pub tree_generator: String,
    pub head_style: String,
    pub valid_mounts: Vec<CataloguePlateMount>,
    pub stiffness_paths: Vec<String>,
    pub frame_classes: Vec<CatalogueFrameClass>,
}

/// Drive kinematics for the axis pulse-rate calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogueDrive {
    Belt,
    Screw,
    Rack,
    Rotary,
    Capstan,
    Friction,
    Linear,
}

/// A sourced engineering property; an omitted property is unknown for the selected component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueProperty {
    pub value: f64,
    pub unit: String,
}

/// One searchable and directly loadable catalogue entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CatalogueEntry {
    pub id: String,
    pub category: CatalogueCategory,
    pub family: String,
    pub name: String,
    pub summary: String,
    pub choose_when: String,
    #[serde(default)]
    pub costs: Vec<String>,
    pub support: CatalogueSupport,
    pub support_note: String,
    #[serde(default)]
    pub params: Vec<CatalogueParameter>,
    #[serde(default)]
    pub presets: Vec<CataloguePreset>,
    pub visual: CatalogueVisual,
    pub mass: Option<CatalogueQuantity>,
    pub centre_of_mass: Option<[CatalogueQuantity; 3]>,
    pub maps_to: CatalogueMapping,
    #[serde(default)]
    pub config_modules: Vec<String>,
    #[serde(default)]
    pub pins: Vec<CataloguePin>,
    pub power_w: Option<CatalogueQuantity>,
    #[serde(default)]
    pub requires: Vec<String>,
    /// At least one of these compatible entries is needed when the list is nonempty.
    #[serde(default)]
    pub requires_any_of: Vec<String>,
    #[serde(default)]
    pub suggests: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    pub sources: Vec<CatalogueSource>,
    pub head: Option<CatalogueHead>,
    pub architecture: Option<CatalogueArchitecture>,
    pub drive: Option<CatalogueDrive>,
    #[serde(default)]
    pub properties: BTreeMap<String, CatalogueProperty>,
    /// Future workshop metadata retained by the loader and excluded from the wizard response.
    #[serde(default, skip_serializing)]
    #[ts(skip)]
    pub shop: Option<toml::Table>,
    /// Future workshop inventory metadata retained by the loader.
    #[serde(default, skip_serializing)]
    #[ts(skip)]
    pub item: Option<toml::Table>,
}
