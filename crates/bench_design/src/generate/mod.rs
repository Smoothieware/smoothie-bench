//! Resolves a guided design into the ordinary machine definition, using catalogue entries as inputs.
mod accessories;
mod advice;
mod axes;
mod changer;
mod coupled;
mod delta_advice;
mod delta_head;
mod electronics;
mod inference;
mod linear_delta;
mod persistence;
mod physics;
mod presets;
mod purpose_rules;
mod rotary_delta;
mod router;
mod router_parts;
mod router_rules;
mod scara;
mod screw_chart;
mod saved_advice;
mod tools;
mod trunnion;
mod touch_probe;

use crate::{Catalogue, CatalogueCategory, CatalogueEntry, CatalogueValue, EvaluatedCataloguePart};
use bench_config::definition::design::{DesignParamValue, FrameClass, MachineDesign, ToolMounting};
use bench_config::definition::{
    EnvironmentDefinition, KinematicTreeDefinition, KinematicsDefinition, LinkDefinition, PowerOnDefinition,
    CURRENT_SCHEMA_VERSION,
};
use bench_config::{DefinitionFinding, MachineDefinition};
use bench_types::{LinkId, MachineId};
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

pub(crate) use advice::blocking;
pub(crate) use advice::warning;
pub use advice::DesignFinding;
pub use axes::{propose_axis, DesignAxisOption, DesignAxisProposal, DesignAxisRequest};
pub use electronics::DesignWiring;
pub use inference::{infer_design, DesignInference};
pub use persistence::{preserve_expert_edits, preview_expert_edits, review_expert_edits, DesignMergeField};
pub use physics::DesignEstimate;
pub use presets::{golden_designs, router_preset, DesignPreset};
pub(crate) use router::box_visual;
pub use router::RouterCapability;
pub use saved_advice::{
    change_design_acknowledgement, saved_design_advice, AcknowledgementError, DesignAcknowledgementChange,
    SavedDesignAdvice,
};

/// Request for a deterministic evaluation or a definition write.
#[derive(Debug, Clone, serde::Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignRequest {
    /// Display name. On writes the server derives or preserves the id.
    pub name: String,
    /// All current answers.
    pub design: MachineDesign,
}

/// Evaluation of saved answers; missing or unsupported choices carry explicit findings.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignEvaluation {
    /// The ordinary definition, if the answers could be generated.
    pub definition_preview: Option<MachineDefinition>,
    /// A preview tree exists even before a supported architecture is chosen.
    pub kinematic_tree: KinematicTreeDefinition,
    /// Advice and generation limitations.
    pub findings: Vec<DesignFinding>,
    /// Structural findings from the ordinary definition and saved answers.
    pub definition_findings: Vec<DefinitionFinding>,
    /// Known travel and first-order estimates for a generated router.
    pub capability: Option<RouterCapability>,
    /// Envelope of the table reachable by the generated spindle.
    pub reach_areas: Vec<DesignReachArea>,
    /// Head plate polygons in millimetres, in each head's layout datum.
    pub plate_outlines: Vec<crate::layout::DesignPlateOutline>,
    /// Monotonic curve samples for the calculated capability estimates.
    pub charts: Vec<DesignChart>,
    /// Numerical estimates with their inputs, provenance and known limits.
    pub estimates: Vec<DesignEstimate>,
    /// The drive, guide, motor and switch choices the generator used, saved rows and catalogue defaults alike.
    pub axis_choices: Vec<bench_config::definition::design::AxisDesign>,
    /// Firmware-side pins selected or assigned in the wizard.
    pub wiring: Option<DesignWiring>,
    /// All requirements for creating or updating a machine were met.
    pub ready: bool,
}

/// A capability curve with explicit units and source.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[allow(missing_docs)]
pub struct DesignChart {
    pub id: String,
    pub label: String,
    pub x_unit: String,
    pub y_unit: String,
    pub series: Vec<[f64; 2]>,
    pub source: String,
    /// The design's own point on the x axis, when the chart knows it.
    pub operating_x: Option<f64>,
    /// A name for each point of `series`, for charts whose x is a part number rather than a length.
    pub point_labels: Vec<String>,
}

/// A rectangular area traced by a tool in its ordinary machine coordinates.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[allow(missing_docs)]
pub struct DesignReachArea {
    pub tool_instance_id: String,
    pub min_mm: [f64; 2],
    pub max_mm: [f64; 2],
}

impl DesignEvaluation {
    fn new() -> Self {
        Self {
            definition_preview: None,
            kinematic_tree: neutral_tree(),
            findings: Vec::new(),
            definition_findings: Vec::new(),
            capability: None,
            reach_areas: Vec::new(),
            plate_outlines: Vec::new(),
            charts: Vec::new(),
            estimates: Vec::new(),
            axis_choices: Vec::new(),
            wiring: None,
            ready: false,
        }
    }

    fn preview_neutral_tools(&mut self, tools: &[ResolvedTool<'_>]) {
        let Some(head) = self.kinematic_tree.links.last_mut() else { return };
        let mut x = 0.0;
        for tool in tools {
            let width = crate::layout::body_width(tool);
            x += width * 0.5;
            head.visual.extend(tool.part.visuals.iter().cloned().map(|mut visual| {
                visual.offset.translation[0] += x;
                visual
            }));
            x += width * 0.5 + 15.0;
        }
    }
}

pub(crate) struct ResolvedTool<'a> {
    pub(crate) choice: &'a bench_config::definition::design::ToolChoice,
    pub(crate) entry: &'a CatalogueEntry,
    pub(crate) part: EvaluatedCataloguePart,
}

pub(crate) fn values(params: &BTreeMap<String, DesignParamValue>) -> BTreeMap<String, CatalogueValue> {
    params
        .iter()
        .map(|(key, value)| {
            let value = match value {
                DesignParamValue::Number(n) => CatalogueValue::Number(*n),
                DesignParamValue::Text(s) => CatalogueValue::Text(s.clone()),
                DesignParamValue::Boolean(b) => CatalogueValue::Boolean(*b),
            };
            (key.clone(), value)
        })
        .collect()
}

pub(crate) fn number(values: &BTreeMap<String, CatalogueValue>, key: &str) -> Option<f64> {
    match values.get(key) {
        Some(CatalogueValue::Number(value)) => Some(*value),
        _ => None,
    }
}

pub(crate) fn resolve_tools<'a>(
    design: &'a MachineDesign,
    catalogue: &'a Catalogue,
    findings: &mut Vec<DesignFinding>,
) -> Vec<ResolvedTool<'a>> {
    let mut tools = Vec::new();
    for tool in &design.tools {
        let Some(entry) = lookup(catalogue, &tool.catalogue_id, CatalogueCategory::Tool) else {
            findings.push(blocking(
                "WIZ_UNKNOWN_PART",
                "tools",
                &tool.tool_instance_id,
                format!("Tool catalogue entry {} is unavailable.", tool.catalogue_id),
            ));
            continue;
        };
        match entry.evaluate(&values(&tool.params)) {
            Ok(part) => tools.push(ResolvedTool { choice: tool, entry, part }),
            Err(error) => {
                findings.push(blocking("WIZ_PART_PARAMETERS", "tools", &tool.tool_instance_id, error));
            }
        }
    }
    tools.sort_by(|a, b| a.choice.tool_instance_id.cmp(&b.choice.tool_instance_id));
    tools
}

pub(crate) fn lookup<'a>(
    catalogue: &'a Catalogue,
    id: &str,
    category: CatalogueCategory,
) -> Option<&'a CatalogueEntry> {
    catalogue.get(id).filter(|entry| entry.category == category)
}

pub(crate) fn frame_name(frame: &FrameClass) -> &'static str {
    match frame {
        FrameClass::Light => "light",
        FrameClass::Medium => "medium",
        FrameClass::Heavy => "heavy",
    }
}

/// Generate a dimensioned preview and, when all required choices are supported, an ordinary definition.
#[must_use]
pub fn evaluate_design(
    request: &DesignRequest,
    machine_id: MachineId,
    catalogue: &Catalogue,
) -> DesignEvaluation {
    let design = &request.design;
    let mut result = DesignEvaluation::new();
    result.definition_findings = bench_config::validate::check_design_answers(design);
    if !result.definition_findings.is_empty() {
        return result;
    }
    if design.catalogue_version != catalogue.view().version {
        result.findings.push(blocking("WIZ_CATALOGUE_VERSION", "purpose", "catalogue",
            "The saved catalogue version is unavailable. Review the current catalogue before using this design."));
        return result;
    }
    let tools = resolve_tools(design, catalogue, &mut result.findings);
    result.preview_neutral_tools(&tools);
    result.plate_outlines = crate::layout::evaluate(design, &tools, &mut result.findings);
    let Some(choice) = &design.architecture else { return result };
    let Some(architecture) = lookup(catalogue, &choice.catalogue_id, CatalogueCategory::Architecture) else {
        result.findings.push(blocking(
            "WIZ_UNKNOWN_PART",
            "architecture",
            &choice.catalogue_id,
            format!("Architecture {} is unavailable.", choice.catalogue_id),
        ));
        return result;
    };
    let settings = match architecture.parameter_values(&values(&choice.params)) {
        Ok(settings) => settings,
        Err(error) => {
            result.findings.push(blocking(
                "WIZ_PART_PARAMETERS",
                "architecture",
                &choice.catalogue_id,
                error,
            ));
            return result;
        }
    };
    let Some(topology) = &architecture.architecture else { return result };
    if matches!(topology.tree_generator.as_str(), "linear_delta_tool" | "linear_delta_part") {
        delta_advice::evaluate(design, &settings, &mut result);
    }
    let generated_delta = linear_delta::supported(&architecture.id)
        && topology.tree_generator == "linear_delta_tool"
        && topology.firmware_solution.as_deref() == Some("linear_delta");
    let generated_rotary = architecture.id == rotary_delta::MOVING_TOOL
        && topology.tree_generator == "rotary_delta_tool"
        && topology.firmware_solution.as_deref() == Some("rotary_delta");
    if !router::supports(&architecture.id) && !generated_delta && !generated_rotary {
        if let Some(code) =
            topology.firmware_finding.as_ref().filter(|_| topology.firmware_solution.is_none())
        {
            result.findings.push(blocking(
                "WIZ_FIRMWARE_KINEMATICS",
                "architecture",
                &architecture.id,
                format!(
                    "The catalogue reports no qualified firmware arm solution for {} ({code}).",
                    architecture.name
                ),
            ));
        } else {
            result.findings.push(blocking(
                "WIZ_ARCHITECTURE_GENERATOR",
                "architecture",
                &architecture.id,
                format!("{} has no verified machine generator in this build.", architecture.name),
            ));
        }
        return result;
    }
    let class = design.frame_class.as_ref().map_or("medium", frame_name);
    let Some(frame) = topology.frame_classes.iter().find(|frame| frame.class == class) else {
        result.findings.push(blocking(
            "WIZ_FRAME_UNAVAILABLE",
            "architecture",
            class,
            "The catalogue does not provide this frame class.",
        ));
        return result;
    };
    if request.name.trim().is_empty() {
        result.findings.push(blocking("WIZ_NAME_REQUIRED", "purpose", "name", "Enter a machine name."));
    }
    if design.electronics.board_ids.len() > 1 {
        result.findings.push(blocking(
            "WIZ_BOARD_COUNT",
            "electronics",
            "board",
            "The router generator handles one Prime board.",
        ));
    }
    let mut visual_accessories = Vec::new();
    let mut outputs = Vec::new();
    let mut changers = Vec::new();
    for accessory in &design.accessories {
        let entry = lookup(catalogue, &accessory.catalogue_id, CatalogueCategory::Accessory)
            .or_else(|| lookup(catalogue, &accessory.catalogue_id, CatalogueCategory::Changer));
        let evaluated = entry.and_then(|entry| entry.evaluate(&values(&accessory.params)).ok());
        if let (Some(entry), Some(part)) = (entry, evaluated) {
            if let Some(kind) = changer::kind(&entry.id) {
                changers.push(changer::Changer { placement: accessory, kind, name: entry.name.clone(), part });
                continue;
            }
            if accessories::Output::handles(entry.maps_to) {
                let (name, mapping) = (entry.name.clone(), entry.maps_to);
                outputs.push(accessories::Output { placement: accessory, name, mapping });
            } else if entry.maps_to != crate::CatalogueMapping::Unmodelled {
                result.findings.push(advice::warning(
                    design,
                    ("WIZ_ACCESSORY_VISUAL_ONLY", "accessories"),
                    &accessory.instance_id,
                    format!("{} is only drawn; it is not wired or simulated.", entry.name),
                    &serde_json::json!(entry.id),
                    vec!["The guided generator writes fans, relay loads and tool changers.".into()],
                    None,
                ));
            }
            visual_accessories.push((accessory, part));
            continue;
        }
        let message = entry.map_or_else(
            || format!("Accessory {} is unavailable.", accessory.catalogue_id),
            |entry| format!("The settings of {} are not valid.", entry.name),
        );
        result.findings.push(blocking(
            "WIZ_ACCESSORY_GENERATOR",
            "accessories",
            &accessory.instance_id,
            message,
        ));
    }
    if changers.len() > 1 {
        result.findings.push(blocking(
            "WIZ_CHANGER_COUNT",
            "accessories",
            "changer",
            "The head's spindle serves one tool changer.",
        ));
    }
    let probes = tools.iter().filter(|row| touch_probe::is_probe(&row.entry.id)).count();
    let mut devices: Vec<&ResolvedTool<'_>> =
        tools.iter().filter(|row| !touch_probe::is_probe(&row.entry.id)).collect();
    // The first device sets the machine's physics; a spindle leads because milling loads the frame most.
    devices.sort_by_key(|row| tools::role(row) != Some(tools::ToolRole::Spindle));
    let extruders = devices.iter().filter(|row| tools::role(row) == Some(tools::ToolRole::Extruder)).count();
    let valid_tools = !devices.is_empty()
        && probes <= 1
        && devices.iter().all(|row| tools::role(row).is_some())
        && extruders <= tools::MAX_EXTRUDERS
        && tools.len() == design.tools.len();
    if design.heads.len() != 1 || !valid_tools {
        result.findings.push(blocking(
            "WIZ_ROUTER_TOOL_COUNT",
            "tools",
            "router",
            "The guided generator needs at least one spindle, laser, extruder, pen or drawn knife on one head, at most three extruders and one 3D touch probe.",
        ));
        return result;
    }
    for tool in &tools {
        if !matches!(&tool.choice.mounting, ToolMounting::Head { head_id } if head_id == &design.heads[0].head_id)
        {
            result.findings.push(blocking(
                "WIZ_TOOL_GENERATOR",
                "tools",
                &tool.choice.tool_instance_id,
                format!("Mount {} on the active head.", tool.entry.name),
            ));
            return result;
        }
        if !requirements_met(tool.entry, design) {
            result.findings.push(blocking(
                "WIZ_REQUIRED_COMPONENT",
                "tools",
                &tool.choice.tool_instance_id,
                format!("{} requires components outside this mill workflow.", tool.entry.name),
            ));
            return result;
        }
    }
    let probe = tools.iter().find(|row| touch_probe::is_probe(&row.entry.id));
    let set = tools::ToolSet { devices, probe, changers, outputs };
    router::generate(request, machine_id, catalogue, &set, frame, &settings, &mut result);
    place_visual_accessories(&visual_accessories, &mut result);
    purpose_rules::evaluate(design, &tools, &mut result.findings);
    result
}

/// Whether the design holds the components a tool lists as required: every `requires` entry, and one of
/// `requires_any_of` when that list is not empty.
fn requirements_met(entry: &CatalogueEntry, design: &MachineDesign) -> bool {
    let present = |id: &String| {
        design.accessories.iter().any(|row| &row.catalogue_id == id)
            || design.tools.iter().any(|row| &row.catalogue_id == id)
    };
    entry.requires.iter().all(present) && (entry.requires_any_of.is_empty() || entry.requires_any_of.iter().any(present))
}

fn neutral_tree() -> KinematicTreeDefinition {
    use bench_config::definition::{JointDefinition, JointKind, JointValueSource, Transform};
    let frame = LinkId::new("frame");
    let joint = bench_types::JointId::new("stand");
    KinematicTreeDefinition {
        root: frame.clone(),
        links: vec![
            LinkDefinition {
                link_id: frame.clone(),
                parent_joint: None,
                origin: Transform::default(),
                visual: Vec::new(),
                collision: Vec::new(),
                attachments: Vec::new(),
            },
            LinkDefinition {
                link_id: LinkId::new("head"),
                parent_joint: Some(joint.clone()),
                origin: Transform { translation: [0.0, 0.0, 300.0], ..Transform::default() },
                visual: vec![router::box_visual(
                    [120.0, 120.0, 18.0],
                    [0.0, 0.0, -9.0],
                    [0.28, 0.32, 0.37, 1.0],
                )],
                collision: Vec::new(),
                attachments: Vec::new(),
            },
        ],
        joints: vec![JointDefinition {
            joint_id: joint,
            parent_link: frame,
            kind: JointKind::Fixed,
            axis_in_parent: [0.0, 0.0, 1.0],
            value_source: JointValueSource::Constant { value: 0.0 },
            limits: None,
            scale: 1.0,
            offset: 0.0,
        }],
    }
}

fn base_definition(
    request: &DesignRequest,
    machine_id: MachineId,
    tree: KinematicTreeDefinition,
) -> MachineDefinition {
    let mut design = request.design.clone();
    // Field hashes are output provenance, never trusted from an API request.
    design.generated_fields.clear();
    MachineDefinition {
        schema_version: CURRENT_SCHEMA_VERSION,
        machine_id,
        name: request.name.trim().to_owned(),
        description: String::new(),
        controller: Default::default(),
        kinematics: KinematicsDefinition::Cartesian,
        axes: Vec::new(),
        actuators: Vec::new(),
        tree,
        tools: Vec::new(),
        peripherals: Vec::new(),
        endstops: Vec::new(),
        probes: Vec::new(),
        workholding: Vec::new(),
        cameras: Vec::new(),
        environment: EnvironmentDefinition::default(),
        power_on: PowerOnDefinition::default(),
        processes: Vec::new(),
        inputs: Vec::new(),
        pin_bindings: Vec::new(),
        field_notes: Vec::new(),
        milling: None,
        plot_sheet: None,
        design: Some(design),
    }
}

/// Draws accessories that only add a shape: each part's visuals join the named link of the generated tree.
fn place_visual_accessories(
    accessories: &[(&bench_config::definition::design::AccessoryPlacement, EvaluatedCataloguePart)],
    result: &mut DesignEvaluation,
) {
    for (accessory, part) in accessories {
        let mut missing = false;
        if let Some(definition) = result.definition_preview.as_mut() {
            if let Some(link) =
                definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == accessory.parent_link)
            {
                link.visual.extend(
                    part.visuals
                        .iter()
                        .map(|visual| crate::layout::place_visual(visual, accessory.transform)),
                );
                result.kinematic_tree = definition.tree.clone();
            } else {
                missing = true;
            }
        }
        if missing {
            result.ready = false;
            result.findings.push(blocking(
                "WIZ_ACCESSORY_LINK",
                "accessories",
                &accessory.instance_id,
                format!("The generated machine has no link named {}.", accessory.parent_link),
            ));
        }
    }
}
