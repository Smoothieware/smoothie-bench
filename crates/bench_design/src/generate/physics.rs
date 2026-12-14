//! First-order design estimates from the known components of the generated Cartesian tree.
use super::{axes::RouterAxis, DesignChart, DesignRequest, ResolvedTool};
use crate::{Catalogue, CatalogueFrameClass, CatalogueValue};
use bench_config::definition::design::AxisDesign;
use bench_config::definition::{JointValueSource, KinematicTreeDefinition};
use bench_config::tool_library::ToolDefinition;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use std::sync::OnceLock;
use ts_rs::TS;

const FIRMWARE_LIMIT: &str =
    "Pinned SmoothieV2 firmware, Robot.cpp and main.cpp: StepTicker frequency divided by pulses per mm.";
const SCREW_SPEED: &str = "https://www.thk.com/jp/en/products/ball_screw/selection/0014/ — rotational speed from feed, lead and reduction";
const SCREW_TORQUE: &str = "https://www.thk.com/eu/en/products/ball_screw/selection/0013/ — load torque, evaluated at ideal efficiency";
const TIPPING_REFERENCE: &str =
    "https://engineeringstatics.org/Chapter_09-slipping-vs--tipping.html — moments at the support edge";

#[derive(Deserialize)]
struct StandardGravity {
    value_m_s2: f64,
    source: String,
}

fn gravity() -> &'static StandardGravity {
    static VALUE: OnceLock<StandardGravity> = OnceLock::new();
    VALUE.get_or_init(|| {
        toml::from_str(include_str!("../../catalogue/constants/standard_gravity.toml"))
            .expect("validated standard gravity constant")
    })
}

/// One numerical estimate or a reason the figure is unavailable.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[allow(missing_docs)]
pub struct DesignEstimate {
    pub id: String,
    pub label: String,
    pub axis: Option<String>,
    pub value: Option<f64>,
    pub unit: &'static str,
    pub formula_id: &'static str,
    pub formula: &'static str,
    pub inputs: Vec<String>,
    pub assumptions: Vec<String>,
    pub sources: Vec<String>,
    pub margin: Option<f64>,
    pub unavailable_reason: Option<&'static str>,
}

pub(super) fn estimate(
    id: &str,
    label: &str,
    axis: Option<&str>,
    quantity: (Option<f64>, &'static str),
    formula: (&'static str, &'static str),
) -> DesignEstimate {
    DesignEstimate {
        id: id.into(),
        label: label.into(),
        axis: axis.map(str::to_owned),
        value: quantity.0.filter(|value| value.is_finite()),
        unit: quantity.1,
        formula_id: formula.0,
        formula: formula.1,
        inputs: Vec::new(),
        assumptions: Vec::new(),
        sources: Vec::new(),
        margin: None,
        unavailable_reason: None,
    }
}

struct MemberMass {
    link: String,
    name: String,
    mass: Option<f64>,
    sources: Vec<String>,
}

/// The guide carriage blocks of one axis, when the chosen guide size has a sourced block mass. They ride on
/// the link that the axis moves.
fn carriage_mass(
    axis: &RouterAxis,
    choices: &[AxisDesign],
    catalogue: &Catalogue,
    tree: &KinematicTreeDefinition,
) -> Option<MemberMass> {
    let choice = choices.iter().find(|row| row.axis_group == axis.name)?;
    let entry = catalogue.get(&choice.guide.catalogue_id)?;
    // The chosen value of a parameter, else the catalogue default.
    let chosen = super::values(&choice.guide.params);
    let param = |key: &str| {
        super::number(&chosen, key).or_else(|| {
            let default = entry.params.iter().find(|row| row.key == key)?.default.clone();
            match default {
                CatalogueValue::Number(value) => Some(value),
                _ => None,
            }
        })
    };
    let width = param("rail_width_mm")?;
    let preset = entry
        .presets
        .iter()
        .find(|preset| super::number(&preset.values, "rail_width_mm") == Some(width))?;
    let block = preset.properties.get("carriage_mass_kg")?.value;
    let blocks = param("rail_count")? * param("carriage_count")?;
    let joint = tree.joints.iter().find(
        |joint| matches!(joint.value_source, JointValueSource::Axis { axis: id } if id == axis.axis.axis_id),
    )?;
    let link = tree.links.iter().find(|row| row.parent_joint.as_ref() == Some(&joint.joint_id))?;
    Some(MemberMass {
        link: link.link_id.as_str().to_owned(),
        name: format!("{} guide carriage blocks ({blocks:.0} × {block:.3} kg)", axis.name.to_uppercase()),
        mass: Some(blocks * block),
        sources: entry
            .sources
            .iter()
            .filter(|source| source.fields.iter().any(|field| field.contains("carriage_mass_kg")))
            .map(|source| source.reference.clone())
            .collect(),
    })
}

fn moves_with<'a>(tree: &'a KinematicTreeDefinition, link: &'a str, axis: &RouterAxis) -> bool {
    let mut link = link;
    for _ in &tree.links {
        let Some(joint) = tree
            .links
            .iter()
            .find(|row| row.link_id.as_str() == link)
            .and_then(|row| row.parent_joint.as_ref())
            .and_then(|id| tree.joints.iter().find(|joint| &joint.joint_id == id))
        else {
            return false;
        };
        if matches!(joint.value_source, JointValueSource::Axis { axis: id } if id == axis.axis.axis_id) {
            return true;
        }
        link = joint.parent_link.as_str();
    }
    false
}

fn frame_sources(request: &DesignRequest, catalogue: &Catalogue, frame: &CatalogueFrameClass) -> Vec<String> {
    let prefix = format!("architecture.frame_classes.{}.", frame.class);
    request
        .design
        .architecture
        .as_ref()
        .and_then(|choice| catalogue.get(&choice.catalogue_id))
        .into_iter()
        .flat_map(|entry| &entry.sources)
        .filter(|source| source.fields.iter().any(|field| field.starts_with(&prefix)))
        .map(|source| source.reference.clone())
        .collect()
}

fn tool_mass(tool: &ResolvedTool<'_>) -> MemberMass {
    MemberMass {
        link: "head".into(),
        name: tool.entry.name.clone(),
        mass: tool.part.mass_kg,
        sources: tool
            .entry
            .sources
            .iter()
            .filter(|source| source.fields.iter().any(|field| field == "mass" || field.starts_with("mass.")))
            .map(|source| source.reference.clone())
            .collect(),
    }
}

pub(super) fn evaluate(
    request: &DesignRequest,
    definition: &bench_config::MachineDefinition,
    catalogue: &Catalogue,
    frame: &CatalogueFrameClass,
    axes_and_choices: (&[RouterAxis; 3], &[AxisDesign]),
    tools: (&ResolvedTool<'_>, Option<&ResolvedTool<'_>>),
    cutter: Option<&ToolDefinition>,
) -> (Vec<DesignEstimate>, Vec<DesignChart>) {
    let (axes, choices) = axes_and_choices;
    let sources = frame_sources(request, catalogue, frame);
    let mut masses = vec![
        MemberMass {
            link: "gantry".into(),
            name: "One gantry beam".into(),
            mass: frame.moving_beam_mass_kg(axes[0].rail_mm),
            sources: sources.clone(),
        },
        MemberMass {
            link: "gantry".into(),
            name: "Gantry hardware and joints".into(),
            mass: None,
            sources: Vec::new(),
        },
        MemberMass {
            link: "x_carriage".into(),
            name: "X carriage and guides".into(),
            mass: None,
            sources: Vec::new(),
        },
        MemberMass {
            link: "head".into(),
            name: "Plate, mounts and Z carriage".into(),
            mass: None,
            sources: Vec::new(),
        },
        MemberMass { link: "table".into(), name: "Table and workholding".into(), mass: None, sources: Vec::new() },
        MemberMass { link: "saddle".into(), name: "Saddle and guides".into(), mass: None, sources: Vec::new() },
        MemberMass {
            link: "table".into(),
            name: "Declared part mass".into(),
            mass: Some(request.design.purpose.part_mass_kg),
            sources: vec!["Wizard Purpose answers, declared part mass.".into()],
        },
        tool_mass(tools.0),
    ];
    if let Some(probe) = tools.1 {
        masses.push(tool_mass(probe));
    }
    for axis in axes {
        masses.extend(carriage_mass(axis, choices, catalogue, &definition.tree));
    }
    let mut estimates = Vec::new();
    let charts: Vec<DesignChart> = axes.iter().filter_map(|axis| mass_chart(axis, &definition.tree, &masses)).collect();
    for axis in axes {
        axis_estimates(axis, &definition.tree, &masses, &mut estimates);
        motor_torque_margin(axis, catalogue, &mut estimates);
        if moves_with(&definition.tree, "table", axis) && axis.name != "z" {
            estimates.push(tipping_estimate(&request.design, axis));
        }
    }
    let tolerance = request.design.purpose.tolerance_mm;
    let span = axes[0].rail_mm;
    let has_beam = !super::router::is_column_mill(&request.design);
    let stiffness =
        has_beam.then(|| frame.stiffness_at_span(span)).flatten().map(|values| values[0].min(values[1]));
    let mut beam = estimate(
        "beam_load_at_tolerance",
        "Beam load at target deflection",
        None,
        (stiffness.map(|k| k * tolerance), "N"),
        ("centre_load", "F = K × δ"),
    );
    if has_beam {
        beam.inputs.extend([format!("Beam span {span:.2} mm"), format!("Target {tolerance:.6} mm")]);
        if let Some(value) = stiffness {
            beam.inputs.push(format!("Lower transverse stiffness {value:.3} N/mm"));
        } else {
            beam.unavailable_reason = Some("This frame has no sourced transverse beam stiffness.");
        }
        beam.assumptions.push("Simply supported beam with a centre load. Whole-machine compliance and cutting loads require separate estimates.".into());
        beam.sources = sources;
        estimates.push(beam);
    }
    let rpm = super::number(&tools.0.part.values, "max_rpm");
    let edge_speed =
        cutter.zip(rpm).map(|(cutter, rpm)| std::f64::consts::PI * cutter.diameter_mm * rpm / 60_000.0);
    let mut speed = estimate(
        "cutter_edge_speed",
        "Starter cutter surface speed at maximum spindle command",
        None,
        (edge_speed, "m/s"),
        ("cutter_surface_speed", "v = π × D (mm) × rpm / 60,000"),
    );
    if let Some((cutter, rpm)) = cutter.zip(rpm) {
        speed.inputs.extend([
            format!("Cutting diameter {:.2} mm", cutter.diameter_mm),
            format!("Spindle command {rpm:.0} rpm"),
        ]);
        speed.sources.push(format!(
            "Bench tool library ({}) and current spindle catalogue settings.",
            cutter.id.as_str()
        ));
    } else {
        speed.unavailable_reason =
            Some("A compatible starter cutter diameter and a spindle speed are required.");
    }
    estimates.push(speed);
    for (id, label, unit, reason) in [
        ("process_force", "Milling process force", "N", "Cut geometry, feed, material cutting coefficients and spindle output under load are required."),
        ("tool_deflection", "Whole-machine tool-tip deflection", "mm", "Cutting force and stiffness for guides, plate, drive, tool and joints are required."),
        ("physical_speed", "Physical speed and acceleration limits", "", "Complete moving masses, motor torque curves, actual drive ratings and stiffness are required."),
        ("drive_limits", "Drive speed and load limits", "", "Screw root dimensions and supports, belt tension ratings, or rack load ratings depend on the exact component."),
        ("electrical_demand", "Electrical demand", "W", "Selected motor drivers, supplies and spindle input ratings are required."),
        ("vertical_holding", "Unpowered vertical holding", "", "Measured drive back-driving efficiency, holding torque and total Z mass are required."),
    ] {
        let mut row = estimate(id, label, None, (None, unit), ("", ""));
        row.unavailable_reason = Some(reason);
        estimates.push(row);
    }
    (estimates, charts)
}

fn tipping_estimate(
    design: &bench_config::definition::design::MachineDesign,
    axis: &RouterAxis,
) -> DesignEstimate {
    let [width, depth, height] = design.purpose.part_size_mm;
    let base = if axis.name == "x" { width } else { depth };
    let g = gravity();
    let threshold = g.value_m_s2 * 1000.0 * base / height;
    let mut row = estimate(
        "table_tipping_acceleration",
        "Unclamped block tipping threshold",
        Some(axis.name),
        (Some(threshold), "mm/s²"),
        ("tipping_moment", "a = g × (base / 2) / centre-of-mass height"),
    );
    row.inputs.extend([
        format!("Base along {}: {base:.2} mm", axis.name.to_uppercase()),
        format!("Centre of mass at half height: {:.2} mm", height / 2.0),
        format!("Gravity {:.5} m/s²", g.value_m_s2),
        format!("Configured acceleration {:.2} mm/s²", axis.axis.max_acceleration),
    ]);
    row.assumptions.push("Uniform block with enough friction to reach the tipping threshold. Clamping, sliding and cutting forces need separate checks.".into());
    row.margin = Some(threshold - axis.axis.max_acceleration);
    row.sources.extend([TIPPING_REFERENCE.into(), g.source.clone()]);
    row
}

/// Compares the ideal load torque of an axis with the holding torque of its motor's reference model, when it has one.
///
/// Holding torque is the most a stepper gives at standstill; at speed less is available, so a positive margin is
/// necessary but not sufficient, while a negative one means the motor cannot even hold the known load.
fn motor_torque_margin(axis: &RouterAxis, catalogue: &Catalogue, estimates: &mut [DesignEstimate]) {
    let Some(entry) = catalogue.get(&axis.motor_id) else { return };
    let Some(holding) = entry.properties.get("reference_holding_torque_nm") else { return };
    let Some(row) = estimates
        .iter_mut()
        .rev()
        .find(|row| row.id == "ideal_motor_torque_known" && row.axis.as_deref() == Some(axis.name))
    else {
        return;
    };
    let Some(torque) = row.value else { return };
    row.margin = Some(holding.value - torque);
    row.inputs.push(format!("Holding torque of the reference {} motor {:.3} N·m", entry.name, holding.value));
    row.sources.extend(
        entry
            .sources
            .iter()
            .filter(|source| source.fields.iter().any(|field| field.contains("reference_holding_torque_nm")))
            .map(|source| source.reference.clone()),
    );
    row.assumptions.push(
        "Margin is the reference motor's holding torque minus the ideal load torque; holding torque is the standstill maximum and falls with speed."
            .into(),
    );
}

/// One point per part of known mass that moves with the axis: x is the part's number, y its mass.
fn mass_chart(axis: &RouterAxis, tree: &KinematicTreeDefinition, masses: &[MemberMass]) -> Option<DesignChart> {
    let driven: Vec<_> = masses.iter().filter(|row| moves_with(tree, &row.link, axis)).collect();
    let known: Vec<_> = driven.iter().filter_map(|row| row.mass.map(|mass| (row.name.as_str(), mass))).collect();
    if known.is_empty() {
        return None;
    }
    let unknown = driven.len() - known.len();
    let mut sources: Vec<String> = Vec::new();
    for row in &driven {
        for source in &row.sources {
            if !sources.contains(source) {
                sources.push(source.clone());
            }
        }
    }
    Some(DesignChart {
        id: format!("moving_mass_parts_{}", axis.name),
        label: format!(
            "{} moving mass by part; {unknown} more part(s) have no known mass",
            axis.name.to_uppercase()
        ),
        x_unit: "part number".into(),
        y_unit: "kg".into(),
        series: known.iter().enumerate().map(|(index, (_, mass))| [(index + 1) as f64, *mass]).collect(),
        source: sources.join(" | "),
        operating_x: None,
        point_labels: known.iter().map(|(name, _)| (*name).to_string()).collect(),
    })
}

fn axis_estimates(
    axis: &RouterAxis,
    tree: &KinematicTreeDefinition,
    masses: &[MemberMass],
    result: &mut Vec<DesignEstimate>,
) {
    let name = Some(axis.name);
    let ceiling = super::axes::PREVIEW_STEP_HZ / axis.steps_per_mm;
    let mut pulse = estimate(
        "pulse_limit",
        "Firmware pulse ceiling",
        name,
        (Some(ceiling), "mm/s"),
        ("pulse_rate_limit", "v = f / pulses per mm"),
    );
    pulse.inputs.extend([
        format!("Conservative pulse frequency {:.0} Hz", super::axes::PREVIEW_STEP_HZ),
        format!("Calibration {:.4} pulses/mm", axis.steps_per_mm),
    ]);
    pulse.margin = Some((ceiling - axis.axis.max_speed).max(0.0));
    pulse.sources.push(FIRMWARE_LIMIT.into());
    pulse.assumptions.push(
        "Margin is relative to the generated axis speed. Mechanical limits require separate checks.".into(),
    );
    result.push(pulse);

    let driven: Vec<_> = masses.iter().filter(|row| moves_with(tree, &row.link, axis)).collect();
    let known: Vec<_> = driven.iter().filter_map(|row| row.mass.map(|mass| (*row, mass))).collect();
    let partial = (!known.is_empty()).then(|| known.iter().map(|(_, mass)| *mass).sum::<f64>());
    let mut mass = estimate(
        "moving_mass_known",
        "Known moving mass only",
        name,
        (partial, "kg"),
        ("mass_sum", "m = Σ moving component masses"),
    );
    for (member, value) in known {
        mass.inputs.push(format!("{}: {value:.3} kg", member.name));
        mass.sources.extend(member.sources.clone());
    }
    mass.assumptions.extend(
        driven.iter().filter(|row| row.mass.is_none()).map(|row| format!("Mass unavailable: {}.", row.name)),
    );
    mass.assumptions.push("Moving cables, drive parts and other unmeasured hardware are excluded.".into());
    if partial.is_none() {
        mass.unavailable_reason = Some("No moving component has a declared mass for this axis.");
    }
    result.push(mass);

    let g = gravity();
    let acceleration = axis.axis.max_acceleration / 1000.0;
    let vertical = if axis.name == "z" { g.value_m_s2 } else { 0.0 };
    let force = partial.map(|mass| mass * (acceleration + vertical));
    let mut load = estimate(
        "linear_force_known",
        "Force for known moving mass",
        name,
        (force, "N"),
        ("known_inertia_and_gravity", "F = m × (a + vertical gravity)"),
    );
    load.inputs.push(format!("Configured acceleration {:.2} mm/s²", axis.axis.max_acceleration));
    if let Some(value) = partial {
        load.inputs.push(format!("Known moving mass {value:.3} kg"));
    } else {
        load.unavailable_reason = Some("Moving mass is unknown.");
    }
    if vertical > 0.0 {
        load.inputs.push(format!("Upward movement with g = {vertical} m/s²"));
        load.sources.push(g.source.clone());
    }
    load.assumptions.push("Excludes missing masses, friction, preload and process force.".into());
    result.push(load);

    let travel = axis.travel_mm_per_motor_rev;
    let motor_rpm = travel.map(|distance| 60.0 * axis.axis.max_speed / distance);
    let mut speed = estimate(
        "motor_speed",
        "Motor speed at configured travel rate",
        name,
        (motor_rpm, "rpm"),
        ("rotational_kinematics", "rpm = 60 × axis speed / travel per motor turn"),
    );
    speed.inputs.push(format!("Configured speed {:.2} mm/s", axis.axis.max_speed));
    if let Some(travel) = travel {
        speed.inputs.push(format!("Nominal travel {travel:.4} mm per motor turn, including reduction"));
        speed.sources.push(format!(
            "Catalogue calibration for {} and {}; {SCREW_SPEED}",
            axis.drive_id, axis.motor_id
        ));
    } else {
        speed.unavailable_reason = Some("The selected linear drive has no rotating motor shaft.");
    }
    result.push(speed);
    let torque = travel.zip(force).map(|(step, load)| load * step / (1000.0 * TAU));
    let mut torque_row = estimate(
        "ideal_motor_torque_known",
        "Ideal motor torque for known load",
        name,
        (torque, "N·m"),
        ("ideal_load_torque", "T = F × travel per motor turn / (2π)"),
    );
    if let Some((travel, load)) = travel.zip(force) {
        torque_row.inputs.extend([
            format!("Known axial force {load:.3} N"),
            format!("Travel {travel:.4} mm per motor turn"),
        ]);
        torque_row.sources.push(SCREW_TORQUE.into());
    } else {
        torque_row.unavailable_reason = Some("A known axial load and rotating drive are required.");
    }
    torque_row.assumptions.push("Ideal efficiency. Motor and drive inertia, friction and cutting load are excluded. Motor ratings require manufacturer data.".into());
    result.push(torque_row);
}
