//! Axis sizing and step/direction calibration for the Cartesian router.
use super::{blocking, frame_name, lookup, number, values, DesignFinding, DesignRequest};
use crate::{
    AxisPulseScale, Catalogue, CatalogueCategory, CatalogueFrameClass, CatalogueValue, MotorPulseSource,
};
use bench_config::definition::design::{AxisDesign, ComponentChoice, EndstopChoice, MachineDesign};
use bench_config::definition::{
    ActuatorBinding, ActuatorRole, ActuatorUnit, AxisDefinition, AxisKind, HomeDirection,
};
use bench_types::{ActuatorId, AxisId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

// The pinned firmware Robot.cpp caps travel rate by the StepTicker frequency divided by pulse scale.
// These builds default to 50 kHz in DEBUG and 200 kHz otherwise (main.cpp). The preview reserves
// the lower default, since it is calculated before any board or board-specific frequency exists.
pub(super) const PREVIEW_STEP_HZ: f64 = 50_000.0;

/// Request for comparison of the guided router's linear drive and motor choices.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignAxisRequest {
    /// Current editor answers, including the tolerance target.
    pub request: DesignRequest,
    /// One of the guided router's axis group names, x, y or z.
    pub axis_group: String,
}

/// One catalogue pair measured using the generator's step/direction calibration.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignAxisOption {
    /// Apply this row as an ordinary axis answer to keep the picked calibration.
    pub axis: AxisDesign,
    /// Commanded pulses per millimetre of travel.
    pub steps_per_mm: f64,
    /// Travel commanded by one pulse, in millimetres.
    pub resolution_mm: f64,
    /// Pulse-limited ceiling, before machine, drive or motor limits.
    pub firmware_ceiling_mm_s: f64,
    /// True if one pulse commands no more than the chosen tolerance.
    pub meets_resolution: bool,
}

/// A selection of axis calibrations in the order suggested for comparison.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignAxisProposal {
    /// Group being edited.
    pub axis_group: String,
    /// Current guided calibration when the selected components can be generated.
    pub current: Option<DesignAxisOption>,
    /// Ranked catalogue pairs using each alternative's default calibration.
    pub options: Vec<DesignAxisOption>,
    /// What was compared and what additional measurements are required.
    pub basis: String,
}

pub(super) struct RouterAxis {
    pub(super) servo: bool,
    pub(super) name: &'static str,
    pub(super) axis: AxisDefinition,
    pub(super) actuator: ActuatorBinding,
    pub(super) travel_mm: f64,
    pub(super) rail_mm: f64,
    pub(super) carriage_mm: f64,
    pub(super) steps_per_mm: f64,
    pub(super) travel_mm_per_motor_rev: Option<f64>,
    pub(super) drive_id: String,
    pub(super) motor_id: String,
    pub(super) endstop_min: EndstopChoice,
    pub(super) endstop_max: EndstopChoice,
}

pub(super) fn resolve(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    catalogue: &Catalogue,
    settings: &BTreeMap<String, CatalogueValue>,
    findings: &mut Vec<DesignFinding>,
) -> Option<[RouterAxis; 3]> {
    for axis in &design.axes {
        if !["x", "y", "z"].contains(&axis.axis_group.as_str()) {
            findings.push(blocking(
                "WIZ_AXIS_UNSUPPORTED",
                "axes",
                &axis.axis_group,
                "This router generates X, Y and Z only.",
            ));
        }
    }

    let mut resolved = Vec::new();
    for (index, name) in ["x", "y", "z"].into_iter().enumerate() {
        let row = resolve_axis(design, frame, catalogue, settings, name, index as u8);
        match row {
            Ok(row) => resolved.push(row),
            Err(message) => findings.push(blocking("WIZ_AXIS_INVALID", "axes", name, message)),
        }
    }
    resolved.try_into().ok()
}

/// The saved axis row of each of X, Y and Z, or the default the generator uses in its place.
pub(super) fn choices(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    settings: &BTreeMap<String, CatalogueValue>,
) -> Vec<AxisDesign> {
    ["x", "y", "z"]
        .into_iter()
        .enumerate()
        .filter_map(|(index, name)| {
            let saved = design.axes.iter().find(|row| row.axis_group == name).cloned();
            saved.or_else(|| default_choice(design, frame, settings, name, index as u8).ok())
        })
        .collect()
}

/// The saved tower row, or the shared default of the three linear delta towers.
pub(super) fn tower_choices(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    travel_mm: f64,
) -> Vec<AxisDesign> {
    vec![design.axes.first().cloned().unwrap_or_else(|| tower_choice(frame, travel_mm))]
}

pub(super) fn resolve_towers(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    catalogue: &Catalogue,
    settings: &BTreeMap<String, CatalogueValue>,
    travel_mm: f64,
    findings: &mut Vec<DesignFinding>,
) -> Option<[RouterAxis; 3]> {
    let rows = &design.axes;
    if rows.len() > 1 || rows.first().is_some_and(|axis| axis.axis_group != "towers") {
        findings.push(blocking(
            "WIZ_AXIS_UNSUPPORTED",
            "axes",
            "towers",
            "Linear delta uses one shared calibration for its three towers.",
        ));
        return None;
    }
    let mut choice = rows.first().cloned().unwrap_or_else(|| tower_choice(frame, travel_mm));
    if let Some(travel) = explicit_tower_stroke(design, settings) {
        choice.travel_mm = travel;
    }
    if choice.homing != HomeDirection::Max
        || choice.endstop_max == EndstopChoice::None
        || choice.endstop_min != EndstopChoice::None
    {
        findings.push(blocking(
            "WIZ_AXIS_INVALID",
            "axes",
            "towers",
            "The pinned delta homing sequence requires one upper endstop per tower.",
        ));
        return None;
    }
    let mut resolved = Vec::new();
    for (index, name) in ["x", "y", "z"].into_iter().enumerate() {
        match resolve_choice(&choice, catalogue, settings, name, index as u8) {
            Ok(axis) => resolved.push(axis),
            Err(message) => {
                findings.push(blocking("WIZ_AXIS_INVALID", "axes", "towers", message));
                return None;
            }
        }
    }
    resolved.try_into().ok()
}

fn tower_choice(frame: &CatalogueFrameClass, travel_mm: f64) -> AxisDesign {
    AxisDesign {
        axis_group: "towers".into(),
        guide: component(&frame.guide_id),
        drive: component("ball_screw"),
        motor: component("stepper_nema_23"),
        reduction: 1.0,
        microsteps: 16,
        motor_count: 1,
        travel_mm,
        homing: HomeDirection::Max,
        endstop_min: EndstopChoice::None,
        endstop_max: EndstopChoice::Mechanical,
        brake: false,
        counterbalance: None,
        encoder: false,
    }
}

fn explicit_tower_stroke(design: &MachineDesign, settings: &BTreeMap<String, CatalogueValue>) -> Option<f64> {
    design.architecture.as_ref()?.params.get("tower_travel_mm")?;
    number(settings, "tower_travel_mm")
}

fn resolve_axis(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    catalogue: &Catalogue,
    settings: &BTreeMap<String, CatalogueValue>,
    name: &'static str,
    index: u8,
) -> Result<RouterAxis, String> {
    let fallback;
    let choice = if let Some(choice) = design.axes.iter().find(|row| row.axis_group == name) {
        choice
    } else {
        fallback = default_choice(design, frame, settings, name, index)?;
        &fallback
    };
    resolve_choice(choice, catalogue, settings, name, index)
}

fn component(catalogue_id: &str) -> ComponentChoice {
    ComponentChoice { catalogue_id: catalogue_id.into(), params: BTreeMap::new() }
}

fn default_choice(
    design: &MachineDesign,
    frame: &CatalogueFrameClass,
    settings: &BTreeMap<String, CatalogueValue>,
    name: &'static str,
    index: u8,
) -> Result<AxisDesign, String> {
    let default_homing = if name == "z" { HomeDirection::Max } else { HomeDirection::Min };
    let default_endstop =
        |homing, end| if homing == end { EndstopChoice::Mechanical } else { EndstopChoice::None };
    let margin = number(settings, "axis_margin_mm").ok_or("The architecture needs an axis end margin.")?;
    let travel_key = format!("travel_{name}_mm");
    let requested = number(settings, &travel_key).ok_or("The architecture needs a travel parameter.")?;
    let explicit_travel = design
        .architecture
        .as_ref()
        .is_some_and(|architecture| architecture.params.contains_key(&travel_key));
    let travel_mm = if explicit_travel {
        requested
    } else {
        requested.max(design.purpose.part_size_mm[usize::from(index)] + 2.0 * margin)
    };
    Ok(AxisDesign {
        axis_group: name.into(),
        guide: component(&frame.guide_id),
        drive: component("ball_screw"),
        motor: component("stepper_nema_23"),
        reduction: 1.0,
        microsteps: 16,
        motor_count: 1,
        travel_mm,
        homing: default_homing,
        endstop_min: default_endstop(default_homing, HomeDirection::Min),
        endstop_max: default_endstop(default_homing, HomeDirection::Max),
        brake: false,
        counterbalance: None,
        encoder: false,
    })
}

fn resolve_choice(
    axis: &AxisDesign,
    catalogue: &Catalogue,
    settings: &BTreeMap<String, CatalogueValue>,
    name: &'static str,
    index: u8,
) -> Result<RouterAxis, String> {
    if axis.motor_count != 1 {
        return Err("The single-drive router requires exactly one motor per axis.".into());
    }
    if axis.brake || axis.counterbalance.is_some() || axis.encoder {
        return Err("Brake, counterbalance and encoder wiring is outside this router generator.".into());
    }
    let AxisDesign { travel_mm, reduction, microsteps, homing, .. } = *axis;
    let (endstop_min, endstop_max) = (axis.endstop_min.clone(), axis.endstop_max.clone());
    if matches!(homing, HomeDirection::Min) && endstop_min == EndstopChoice::None
        || matches!(homing, HomeDirection::Max) && endstop_max == EndstopChoice::None
    {
        return Err("The selected homing direction has no endstop.".into());
    }
    let part = |id, category| {
        lookup(catalogue, id, category)
            .ok_or_else(|| format!("Catalogue entry {id} is unavailable for this component."))
    };
    let margin = number(settings, "axis_margin_mm").ok_or("The architecture needs an axis end margin.")?;
    let carriage_minimum =
        number(settings, "carriage_mm").ok_or("The architecture needs a carriage length.")?;
    let guide = part(&axis.guide.catalogue_id, CatalogueCategory::Guide)?;
    let guide_parameters = guide.parameter_values(&values(&axis.guide.params))?;
    let carriage =
        number(&guide_parameters, "carriage_length_mm").unwrap_or(carriage_minimum).max(carriage_minimum);

    let motor = part(&axis.motor.catalogue_id, CatalogueCategory::Motor)?;
    let mut motor_values = values(&axis.motor.params);
    if motor.params.iter().any(|param| param.key == "microsteps") {
        motor_values.insert("microsteps".into(), CatalogueValue::Number(f64::from(microsteps)));
    }
    let motor_parameters = motor.parameter_values(&motor_values)?;
    let pulses = if let Some(full_steps_per_rev) = number(&motor_parameters, "steps_per_rev") {
        MotorPulseSource::Stepper {
            full_steps_per_rev: full_steps_per_rev as u32,
            microsteps: u32::from(microsteps),
        }
    } else if let Some(pulses_per_rev) = number(&motor_parameters, "pulses_per_rev") {
        MotorPulseSource::Servo { pulses_per_rev }
    } else {
        return Err(format!("{} has no supported step/direction calibration.", motor.name));
    };

    let drive = part(&axis.drive.catalogue_id, CatalogueCategory::Drive)?;
    let mut drive_values = values(&axis.drive.params);
    if drive.params.iter().any(|param| param.key == "reduction") {
        drive_values.insert("reduction".into(), CatalogueValue::Number(reduction));
    }
    let AxisPulseScale::PerMillimetre(steps_per_mm) = drive.pulse_scale(&drive_values, pulses)? else {
        return Err("The router axes require a linear drive.".into());
    };
    let (min, max) = if name == "z" { (-travel_mm, 0.0) } else { (0.0, travel_mm) };
    let home_position = if homing == HomeDirection::Min { min } else { max };
    let axis_id = AxisId(char::from(b'x' + index));
    // Initial profile based on the shipped router template. It is a configuration setting,
    // with an additional pulse limit, rather than a prediction of achievable physical speed.
    let max_speed = if name == "z" { 30.0_f64 } else { 100.0_f64 }.min(PREVIEW_STEP_HZ / steps_per_mm);
    let max_acceleration = if name == "z" { 500.0 } else { 1000.0 };
    Ok(RouterAxis {
        servo: matches!(pulses, MotorPulseSource::Servo { .. }),
        name,
        travel_mm,
        rail_mm: travel_mm + carriage + 2.0 * margin,
        carriage_mm: carriage,
        steps_per_mm,
        travel_mm_per_motor_rev: (drive.drive != Some(crate::CatalogueDrive::Linear))
            .then(|| pulses.pulses_per_rev() / steps_per_mm),
        drive_id: drive.id.clone(),
        motor_id: motor.id.clone(),
        endstop_min,
        endstop_max,
        axis: AxisDefinition {
            axis_id,
            kind: AxisKind::Linear,
            min,
            max,
            home_position,
            home_direction: homing,
            max_speed,
            max_acceleration,
            rotary_wraps: false,
        },
        actuator: ActuatorBinding {
            board: None,
            actuator: ActuatorId(index),
            role: ActuatorRole::Motion { axis: axis_id },
            steps_per_unit: Some(steps_per_mm),
            direction_sign: 1,
            unit: ActuatorUnit::Millimetre,
            gear_ratio: 1.0,
        },
    })
}

/// Compares only the verified pulse conversion and firmware rate of each mechanical choice.
#[must_use]
pub fn propose_axis(args: &DesignAxisRequest, catalogue: &Catalogue) -> Option<DesignAxisProposal> {
    let (name, index) = match args.axis_group.as_str() {
        "x" => ("x", 0),
        "y" => ("y", 1),
        "z" | "towers" => ("z", 2),
        _ => return None,
    };
    let design = &args.request.design;
    let architecture = design.architecture.as_ref()?;
    let coupled = super::linear_delta::supported(&architecture.catalogue_id);
    if coupled != (args.axis_group == "towers")
        || (!coupled && !super::router::supports(&architecture.catalogue_id))
    {
        return None;
    }
    let part = lookup(catalogue, &architecture.catalogue_id, CatalogueCategory::Architecture)?;
    let settings = part.parameter_values(&values(&architecture.params)).ok()?;
    let frame_class = design.frame_class.as_ref().map_or("medium", frame_name);
    let frame = part.architecture.as_ref()?.frame_classes.iter().find(|frame| frame.class == frame_class)?;
    let default = if coupled {
        tower_choice(frame, super::linear_delta::Geometry::read(&settings)?.required_stroke())
    } else {
        default_choice(design, frame, &settings, name, index).ok()?
    };
    let mut baseline = design
        .axes
        .iter()
        .find(|row| row.axis_group == args.axis_group)
        .cloned()
        .unwrap_or_else(|| default.clone());
    if let Some(travel) = explicit_tower_stroke(design, &settings) {
        baseline.travel_mm = travel;
    }
    let calibration = |choice: &AxisDesign| {
        let axis = resolve_choice(choice, catalogue, &settings, name, index).ok()?;
        let resolution_mm = 1.0 / axis.steps_per_mm;
        Some(DesignAxisOption {
            axis: choice.clone(),
            steps_per_mm: axis.steps_per_mm,
            resolution_mm,
            firmware_ceiling_mm_s: PREVIEW_STEP_HZ / axis.steps_per_mm,
            meets_resolution: resolution_mm <= design.purpose.tolerance_mm,
        })
    };
    let drives = catalogue.view().entries.iter().filter(|entry| entry.category == CatalogueCategory::Drive);
    let motors: Vec<_> =
        catalogue.view().entries.iter().filter(|entry| entry.category == CatalogueCategory::Motor).collect();
    let mut options = Vec::new();
    for drive in drives {
        for motor in &motors {
            let choice = AxisDesign {
                drive: component(&drive.id),
                motor: component(&motor.id),
                reduction: default.reduction,
                microsteps: default.microsteps,
                ..baseline.clone()
            };
            if choice != baseline {
                options.extend(calibration(&choice));
            }
        }
    }
    options.sort_by(|left, right| {
        right
            .meets_resolution
            .cmp(&left.meets_resolution)
            .then_with(|| {
                if left.meets_resolution && right.meets_resolution {
                    right.firmware_ceiling_mm_s.total_cmp(&left.firmware_ceiling_mm_s)
                } else {
                    left.resolution_mm.total_cmp(&right.resolution_mm)
                }
            })
            .then(left.axis.drive.catalogue_id.cmp(&right.axis.drive.catalogue_id))
            .then(left.axis.motor.catalogue_id.cmp(&right.axis.motor.catalogue_id))
    });
    let mut seen_drives = BTreeSet::new();
    options.retain(|option| seen_drives.insert(option.axis.drive.catalogue_id.clone()));
    options.truncate(8);
    Some(DesignAxisProposal {
        axis_group: args.axis_group.clone(),
        current: calibration(&baseline),
        options,
        basis: if coupled {
            "Calibration applies equally to all three carriages. Pulse spacing and the rate ceiling describe carriage motion. Cartesian tool speed varies over the workspace.".into()
        } else {
            "Alternatives meeting the one-pulse tolerance goal come first, ordered by firmware pulse ceiling. Other choices appear in resolution order. The selected guide stays fixed. Actual speed, load and stiffness require component ratings.".into()
        },
    })
}
