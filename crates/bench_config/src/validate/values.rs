//! Schema version, duplicate ids, limit order, missing steps per unit and thermal parameters.
use crate::definition::{
    ExtruderDefinition, GripperDefinition, MachineDefinition, PeripheralDefinition, ThermalModelParameters,
    CURRENT_SCHEMA_VERSION,
};
use crate::finding::{
    DefinitionFinding, DEF_DUPLICATE_ID, DEF_EXTRUDER_PARAMS, DEF_GRIPPER_PARAMS, DEF_LIMIT_ORDER,
    DEF_MILLING_PARAMS, DEF_PLOT_SHEET, DEF_SCHEMA_VERSION, DEF_STEPS_PER_UNIT_MISSING, DEF_THERMAL_PARAMS,
};
use std::cmp::Ordering;
use std::collections::BTreeSet;

pub(super) fn check(definition: &MachineDefinition, out: &mut Vec<DefinitionFinding>) {
    let legacy_definition = definition.schema_version == 1 && definition.design.is_none();
    if definition.schema_version != CURRENT_SCHEMA_VERSION && !legacy_definition {
        out.push(DefinitionFinding::new(
            DEF_SCHEMA_VERSION,
            "/schema_version",
            format!(
                "schema_version {} is not supported for these fields (this build writes {CURRENT_SCHEMA_VERSION})",
                definition.schema_version
            ),
        ));
    }
    check_duplicates(definition, out);
    check_limits(definition, out);
    for (index, binding) in definition.actuators.iter().enumerate() {
        if binding.steps_per_unit.is_none() {
            out.push(
                DefinitionFinding::new(
                    DEF_STEPS_PER_UNIT_MISSING,
                    format!("/actuators/{index}/steps_per_unit"),
                    format!(
                        "actuator {} has no steps_per_unit: the config generator cannot write it and the value \
                         comes only from the firmware's Declare records",
                        binding.actuator.0
                    ),
                )
                .with_suggestion("set steps_per_unit to the design value"),
            );
        }
    }
    let tool_life = definition.milling.as_ref().and_then(|milling| milling.tool_life_mm3);
    if tool_life.is_some_and(|life| !(life.is_finite() && life > 0.0)) {
        out.push(DefinitionFinding::new(
            DEF_MILLING_PARAMS,
            "/milling/tool_life_mm3".to_owned(),
            "tool_life_mm3 must be finite and above zero".to_owned(),
        ));
    }
    let positive = |value: f64| value.is_finite() && value > 0.0;
    let bad_sheet = definition.plot_sheet.is_some_and(|sheet| {
        !(sheet.origin_mm.iter().all(|v| v.is_finite())
            && sheet.size_mm.into_iter().all(positive)
            && sheet.max_feed_mm_s.is_none_or(positive))
    });
    if bad_sheet {
        out.push(DefinitionFinding::new(
            DEF_PLOT_SHEET,
            "/plot_sheet".to_owned(),
            "the sheet needs a finite corner, a size above zero and, if given, a feed limit above zero"
                .to_owned(),
        ));
    }
    for (index, peripheral) in definition.peripherals.iter().enumerate() {
        match peripheral {
            PeripheralDefinition::Heater(heater) => {
                check_thermal(&heater.thermal, &format!("/peripherals/{index}/thermal"), out);
            }
            PeripheralDefinition::Gripper(gripper) => {
                check_gripper(gripper, &format!("/peripherals/{index}"), out);
            }
            PeripheralDefinition::Extruder(extruder) => {
                check_extruder(extruder, &format!("/peripherals/{index}"), out);
            }
            _ => {}
        }
    }
}

/// Reports the second and later occurrence of each id within one id family.
fn report_duplicates(
    family: &str,
    ids: impl Iterator<Item = (String, String)>,
    out: &mut Vec<DefinitionFinding>,
) {
    let mut seen = BTreeSet::new();
    for (id, path) in ids {
        if !seen.insert(id.clone()) {
            out.push(DefinitionFinding::new(
                DEF_DUPLICATE_ID,
                path,
                format!("{family} id `{id}` is used twice"),
            ));
        }
    }
}

fn check_duplicates(definition: &MachineDefinition, out: &mut Vec<DefinitionFinding>) {
    let tree = &definition.tree;
    report_duplicates(
        "axis",
        definition
            .axes
            .iter()
            .enumerate()
            .map(|(i, a)| (a.axis_id.0.to_string(), format!("/axes/{i}/axis_id"))),
        out,
    );
    report_duplicates(
        "actuator",
        definition.actuators.iter().enumerate().map(|(i, a)| {
            let board = a.board.as_ref().map_or("", |b| b.as_str());
            (format!("{board}:{}", a.actuator.0), format!("/actuators/{i}/actuator"))
        }),
        out,
    );
    report_duplicates(
        "link",
        tree.links.iter().enumerate().map(|(i, l)| (l.link_id.0.clone(), format!("/tree/links/{i}/link_id"))),
        out,
    );
    report_duplicates(
        "joint",
        tree.joints
            .iter()
            .enumerate()
            .map(|(i, j)| (j.joint_id.0.clone(), format!("/tree/joints/{i}/joint_id"))),
        out,
    );
    report_duplicates(
        "tool mount",
        definition
            .tools
            .iter()
            .enumerate()
            .map(|(i, m)| (m.mount_id.clone(), format!("/tools/{i}/mount_id"))),
        out,
    );
    report_duplicates(
        "peripheral",
        definition
            .peripherals
            .iter()
            .enumerate()
            .map(|(i, p)| (p.peripheral_id().to_owned(), format!("/peripherals/{i}/peripheral_id"))),
        out,
    );
    report_duplicates(
        "endstop",
        definition
            .endstops
            .iter()
            .enumerate()
            .map(|(i, e)| (e.endstop_id.clone(), format!("/endstops/{i}/endstop_id"))),
        out,
    );
    report_duplicates(
        "probe",
        definition
            .probes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.probe_id.clone(), format!("/probes/{i}/probe_id"))),
        out,
    );
    report_duplicates(
        "input",
        definition
            .inputs
            .iter()
            .enumerate()
            .map(|(i, x)| (x.input_id.0.clone(), format!("/inputs/{i}/input_id"))),
        out,
    );
    report_duplicates(
        "workholding",
        definition
            .workholding
            .iter()
            .enumerate()
            .map(|(i, w)| (w.workholding_id.clone(), format!("/workholding/{i}/workholding_id"))),
        out,
    );
    report_duplicates(
        "camera",
        definition.cameras.iter().enumerate().map(|(i, c)| (c.id.0.clone(), format!("/cameras/{i}/id"))),
        out,
    );
}

fn check_limits(definition: &MachineDefinition, out: &mut Vec<DefinitionFinding>) {
    if let Some(seeded) = &definition.power_on.seeded_actuator_positions {
        let mut seen = BTreeSet::new();
        for (index, &(actuator, lower, upper)) in seeded.ranges.iter().enumerate() {
            let path = format!("/power_on/seeded_actuator_positions/ranges/{index}");
            if !seen.insert(actuator.0) {
                out.push(DefinitionFinding::new(DEF_DUPLICATE_ID, path.clone(), "duplicate actuator range"));
            }
            if !lower.is_finite() || !(upper - lower).is_finite() || lower >= upper {
                out.push(DefinitionFinding::new(DEF_LIMIT_ORDER, path, "expected finite lower < upper"));
            }
        }
    }
    for (index, axis) in definition.axes.iter().enumerate() {
        if axis.min.partial_cmp(&axis.max) != Some(Ordering::Less) {
            out.push(DefinitionFinding::new(
                DEF_LIMIT_ORDER,
                format!("/axes/{index}/max"),
                format!("axis {}: min {} must be below max {}", axis.axis_id.0, axis.min, axis.max),
            ));
        }
    }
    for (index, joint) in definition.tree.joints.iter().enumerate() {
        if let Some((low, high)) = joint.limits {
            if low.partial_cmp(&high) != Some(Ordering::Less) {
                out.push(DefinitionFinding::new(
                    DEF_LIMIT_ORDER,
                    format!("/tree/joints/{index}/limits"),
                    format!(
                        "joint {}: lower limit {low} must be below upper limit {high}",
                        joint.joint_id.as_str()
                    ),
                ));
            }
        }
    }
}

/// The firmware rejects a `simulation.ini` with a non-finite number or a non-positive time constant, rise,
/// reference resistance, beta or pull-up.
fn check_thermal(thermal: &ThermalModelParameters, path: &str, out: &mut Vec<DefinitionFinding>) {
    let positive = [
        ("time_constant_seconds", thermal.time_constant_seconds),
        ("full_power_rise_c", thermal.full_power_rise_c),
        ("reference_ohms", thermal.reference_ohms),
        ("beta_kelvin", thermal.beta_kelvin),
        ("pullup_ohms", thermal.pullup_ohms),
    ];
    let finite = [
        ("ambient_c", thermal.ambient_c),
        ("initial_c", thermal.initial_c),
        ("reference_c", thermal.reference_c),
        ("parallel_ohms", thermal.parallel_ohms),
        ("sensor_lag_seconds", thermal.sensor_lag_seconds.unwrap_or(0.0)),
    ];
    for (field, value) in positive {
        if !(value.is_finite() && value > 0.0) {
            out.push(DefinitionFinding::new(
                DEF_THERMAL_PARAMS,
                format!("{path}/{field}"),
                format!("{field} = {value} must be finite and positive"),
            ));
        }
    }
    for (field, value) in finite {
        if !value.is_finite() || ((field == "parallel_ohms" || field == "sensor_lag_seconds") && value < 0.0)
        {
            out.push(DefinitionFinding::new(
                DEF_THERMAL_PARAMS,
                format!("{path}/{field}"),
                format!(
                    "{field} = {value} must be finite{}",
                    if value < 0.0 { " and not negative" } else { "" }
                ),
            ));
        }
    }
}

/// Placement limits and jaw opening of a gripper: judging a placement compares distances with them.
fn check_gripper(gripper: &GripperDefinition, path: &str, out: &mut Vec<DefinitionFinding>) {
    let limit = |value: f64| value.is_finite() && value >= 0.0;
    let jaws = gripper.jaw_range_mm.is_none_or(|[min, max]| limit(min) && limit(max) && min <= max);
    for (field, ok) in [
        ("place_tolerance_mm", limit(gripper.place_tolerance_mm)),
        ("max_drop_mm", limit(gripper.max_drop_mm)),
        ("jaw_range_mm", jaws),
        ("place_yaw_tolerance_deg", limit(gripper.place_yaw_tolerance_deg)),
        ("place_target_yaws_deg", gripper.place_target_yaws_deg.iter().all(|yaw| yaw.is_finite())),
    ] {
        if !ok {
            out.push(DefinitionFinding::new(
                DEF_GRIPPER_PARAMS,
                format!("{path}/{field}"),
                format!("{field} must be finite, not negative and in order"),
            ));
        }
    }
}

/// Sizes and spool of an extruder: the flow model divides by them.
fn check_extruder(extruder: &ExtruderDefinition, path: &str, out: &mut Vec<DefinitionFinding>) {
    let spool = &extruder.spool;
    let positive = [
        ("filament_diameter_mm", extruder.filament_diameter_mm),
        ("nozzle_diameter_mm", extruder.nozzle_diameter_mm),
        ("spool/length_mm", spool.length_mm),
        ("spool/density_g_cm3", spool.density_g_cm3),
    ];
    let not_negative = [
        ("min_extrusion_temp_c", extruder.min_extrusion_temp_c),
        ("retraction_detection_mm", extruder.retraction_detection_mm),
    ];
    let bad = positive
        .into_iter()
        .filter(|(_, v)| !(v.is_finite() && *v > 0.0))
        .map(|(f, v)| (f, v, "finite and positive"))
        .chain(
            not_negative
                .into_iter()
                .filter(|(_, v)| !(v.is_finite() && *v >= 0.0))
                .map(|(f, v)| (f, v, "finite and not negative")),
        );
    for (field, value, rule) in bad {
        out.push(DefinitionFinding::new(
            DEF_EXTRUDER_PARAMS,
            format!("{path}/{field}"),
            format!("{field} = {value} must be {rule}"),
        ));
    }
}
