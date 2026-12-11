//! "Import from config" (spec 08 section 8.7): a `MachineDefinition` skeleton from one board's `config.ini`.
//! The tree and joints come from the built-in template of the same arm solution; everything the configuration
//! describes replaces the template's. Values the configuration does not hold are defaulted and noted.
use crate::definition::{
    ActuatorBinding, ActuatorRole, ActuatorUnit, AxisEnd, EndstopBasis, EndstopDefinition,
    ExtruderDefinition, FieldNote, FieldOrigin, HeaterDefinition, HeaterKind, InputDefinition, InputId,
    InputKind, KinematicsDefinition, LaserDefinition, LaserPowerSource, MachineDefinition,
    PeripheralDefinition, PinRef, ProbeDefinition, ProbeKind, ProbeTip, ProcessKind, ProcessSelection,
    RelayDefinition, RelayPurpose, SpoolDefinition, ThermalModelParameters, ToolKind,
};
use crate::machine_templates::machine_template;
use crate::smoothie::{ArmSolution, BoardConfig, ConfigDocument, Valued};
use bench_types::{ActuatorId, AxisId, MachineId};
use serde::de::DeserializeOwned;

/// Travel used when the configuration gives none, mm.
const DEFAULT_TRAVEL_MM: f64 = 200.0;

/// Why a configuration cannot be imported.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// No built-in tree exists for the arm solution.
    #[error("arm_solution {0:?} has no machine skeleton to import into")]
    ArmSolution(String),
    /// A value of the file is not usable.
    #[error("{what}: {value:?} is not usable")]
    Value {
        /// Which value.
        what: String,
        /// As written.
        value: String,
    },
    /// A built-in template is broken or missing.
    #[error("template: {0}")]
    Template(String),
}

/// Reads a string-serialized contract value (ids, pins).
fn typed<T: DeserializeOwned>(what: &str, value: &str) -> Result<T, ImportError> {
    serde_json::from_value(serde_json::Value::String(value.to_owned()))
        .map_err(|_| ImportError::Value { what: what.into(), value: value.into() })
}

/// The pin of an optional key; `nc` and an absent key are no pin.
fn pin(what: &str, value: Option<&Valued<String>>) -> Result<Option<PinRef>, ImportError> {
    match value.map(|v| v.value.trim()) {
        None => Ok(None),
        Some(text) if text.is_empty() || text.eq_ignore_ascii_case("nc") => Ok(None),
        Some(text) => typed(what, text).map(Some),
    }
}

fn note(definition: &mut MachineDefinition, path: String, origin: FieldOrigin, text: &str) {
    definition.field_notes.push(FieldNote { path, origin, note: text.into() });
}

fn base_template(config: &BoardConfig) -> Result<&'static str, ImportError> {
    Ok(match &config.motion.kinematics {
        ArmSolution::Cartesian | ArmSolution::Unrecognised { .. } => "mill_3axis_300",
        ArmSolution::CoreXy => "corexy_printer_250",
        ArmSolution::LinearDelta(_) => "delta_printer_r120",
        ArmSolution::MorganScara { .. } => "pick_place_scara",
        ArmSolution::CoreXz(_) | ArmSolution::RotaryDelta { .. } => {
            return Err(ImportError::ArmSolution(config.motion.arm_solution.value.clone()))
        }
    })
}

/// Builds a definition named `name` with id `machine_id` from `config_text`.
///
/// # Errors
/// [`ImportError`].
pub fn import_config(
    config_text: &str,
    machine_id: &str,
    name: &str,
) -> Result<MachineDefinition, ImportError> {
    let config = BoardConfig::from_document(&ConfigDocument::parse_str(config_text));
    let template = base_template(&config)?;
    let mut definition = machine_template(template)
        .ok_or_else(|| ImportError::Template(template.into()))?
        .definition()
        .map_err(|e| ImportError::Template(e.to_string()))?;
    definition.machine_id = typed::<MachineId>("machine id", machine_id)?;
    definition.name = name.into();
    definition.description = "Imported from config.ini.".into();
    definition.peripherals.clear();
    definition.endstops.clear();
    definition.probes.clear();
    definition.inputs.clear();
    definition.processes.clear();
    definition.pin_bindings.clear();
    definition.field_notes.clear();
    let origin = FieldOrigin::Defaulted;
    note(&mut definition, "/tree".into(), origin, "geometry of a built-in machine: check every dimension");
    kinematics(&config, &mut definition);
    actuators(&config, &mut definition);
    travel(&config, &mut definition);
    endstops(&config, &mut definition)?;
    heaters(&config, &mut definition)?;
    extruders(&config, &mut definition)?;
    laser(&config, &mut definition)?;
    probe(&config, &mut definition)?;
    relays(&config, &mut definition)?;
    tool_mounts(&mut definition)?;
    // Only the drives that exist keep a power-on position.
    let drives: Vec<ActuatorId> = definition.actuators.iter().map(|a| a.actuator).collect();
    definition.power_on.actuator_positions.retain(|(actuator, _)| drives.contains(actuator));
    if let Some(seeded) = &mut definition.power_on.seeded_actuator_positions {
        seeded.ranges.retain(|(actuator, ..)| drives.contains(actuator));
    }
    Ok(definition)
}

fn kinematics(config: &BoardConfig, definition: &mut MachineDefinition) {
    if let (ArmSolution::LinearDelta(delta), KinematicsDefinition::Delta(found)) =
        (&config.motion.kinematics, &mut definition.kinematics)
    {
        found.arm_length = delta.arm_length.value;
        found.tower_radius = delta.arm_radius.value;
        found.tower_radius_trim = delta.tower_offset.each_ref().map(|v| v.value);
        found.tower_angle_trim_deg = delta.tower_angle.each_ref().map(|v| v.value);
        definition.field_notes.push(FieldNote {
            path: "/kinematics".into(),
            origin: FieldOrigin::Imported,
            note: "[linear delta]".into(),
        });
    }
}

fn actuators(config: &BoardConfig, definition: &mut MachineDefinition) {
    // Motion drives keep the template's roles; extruder drives are added with the extruders.
    definition
        .actuators
        .retain(|a| !matches!(a.role, ActuatorRole::Extruder { .. }) && usize::from(a.actuator.0) < 3);
    for binding in &mut definition.actuators {
        if let Some(found) = config.actuators.iter().find(|a| a.index == binding.actuator.0) {
            binding.steps_per_unit = Some(found.steps_per_mm.value);
        }
    }
}

fn travel(config: &BoardConfig, definition: &mut MachineDefinition) {
    // A delta's travel is its geometry; the template limits stay.
    if matches!(definition.kinematics, KinematicsDefinition::Delta(_) | KinematicsDefinition::Scara(_)) {
        return;
    }
    let mut notes = Vec::new();
    for (position, axis) in definition.axes.iter_mut().enumerate() {
        let letter = axis.axis_id.0.to_string();
        let endstop = config.endstops.instances.iter().find(|e| {
            e.enable.value && e.axis.as_ref().is_some_and(|a| a.value.eq_ignore_ascii_case(&letter))
        });
        let length = endstop.and_then(|e| e.max_travel.as_ref()).map(|v| v.value.abs()).filter(|v| *v > 0.0);
        let to_max =
            endstop.and_then(|e| e.homing_direction.as_ref()).is_some_and(|v| v.value == "home_to_max");
        let home = endstop.and_then(|e| e.homing_position.as_ref()).map_or(0.0, |v| v.value);
        let span = length.unwrap_or(DEFAULT_TRAVEL_MM);
        (axis.min, axis.max) = if to_max { (home - span, home) } else { (home, home + span) };
        axis.home_position = home;
        if let Ok(direction) =
            serde_json::from_value(serde_json::Value::String(if to_max { "max" } else { "min" }.into()))
        {
            axis.home_direction = direction;
        }
        if let Some(speed) = config.motion.axis_max_speed.get(position).and_then(Option::as_ref) {
            axis.max_speed = speed.value / 60.0;
        }
        if let Some(acceleration) = &config.motion.default_acceleration {
            axis.max_acceleration = acceleration.value;
        }
        notes.push(FieldNote {
            path: format!("/axes/{position}/max"),
            origin: if length.is_some() { FieldOrigin::Imported } else { FieldOrigin::Defaulted },
            note: if length.is_some() { "max_travel" } else { "travel 200 mm" }.into(),
        });
    }
    definition.field_notes.extend(notes);
    // Joints and the power-on pose follow the new travel.
    let limits: Vec<(String, f64, f64)> = definition
        .axes
        .iter()
        .map(|a| (a.axis_id.0.to_ascii_lowercase().to_string(), a.min, a.max))
        .collect();
    for joint in &mut definition.tree.joints {
        let source = serde_json::to_value(&joint.value_source).unwrap_or_default();
        let named = source["axis"]["axis"]
            .as_str()
            .or_else(|| source["solver_output"]["joint"].as_str())
            .map(str::to_ascii_lowercase);
        if let Some((_, min, max)) = limits.iter().find(|(id, ..)| Some(id.as_str()) == named.as_deref()) {
            joint.limits = Some((*min, *max));
        }
    }
    for (actuator, position) in &mut definition.power_on.actuator_positions {
        if let Some((_, min, max)) = limits.get(usize::from(actuator.0)) {
            *position = f64::midpoint(*min, *max);
        }
    }
}

fn endstops(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    for found in config.endstops.instances.iter().filter(|e| e.enable.value) {
        let Some(pin) = pin("endstop pin", found.pin.as_ref())? else { continue };
        let letter = found.axis.as_ref().map(|a| a.value.to_ascii_lowercase()).unwrap_or_default();
        let Some(axis) =
            definition.axes.iter().find(|a| a.axis_id.0.to_ascii_lowercase().to_string() == letter)
        else {
            continue;
        };
        let to_max = found.homing_direction.as_ref().is_some_and(|v| v.value == "home_to_max")
            || found.name.starts_with("max");
        let (end, suffix, edge) =
            if to_max { (AxisEnd::Max, "max", axis.max) } else { (AxisEnd::Min, "min", axis.min) };
        let id = format!("{letter}_{suffix}");
        if definition.endstops.iter().any(|e| e.endstop_id == id) {
            continue;
        }
        let axis_id: AxisId = axis.axis_id;
        let input: InputId = typed("input id", &id)?;
        definition.inputs.push(InputDefinition {
            input_id: input.clone(),
            pin,
            active_level: true,
            latency_us: None,
            kind: InputKind::Endstop { endstop_id: id.clone() },
        });
        definition.endstops.push(EndstopDefinition {
            endstop_id: id,
            axis: axis_id,
            end,
            input,
            config_instance: Some(found.name.clone()),
            trigger_position: found.homing_position.as_ref().map_or(edge, |v| v.value),
            hysteresis: 0.05,
            position_basis: EndstopBasis::Axis,
            actuator: None,
        });
    }
    Ok(())
}

fn heaters(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    for found in config.temperature_controls.iter().filter(|t| t.enable.value) {
        let heater_pin = pin("heater_pin", found.heater_pin.as_ref())?;
        let sensor = pin("thermistor_pin", found.thermistor_pin.as_ref())?;
        let (Some(heater_pin), Some(sensor_channel)) = (heater_pin, sensor) else {
            let path = format!("/peripherals/{}", found.name);
            note(definition, path, FieldOrigin::Defaulted, "left out: no explicit heater and sensor pins");
            continue;
        };
        let kind = match found.name.as_str() {
            n if n.starts_with("hotend") => HeaterKind::Hotend,
            "bed" => HeaterKind::Bed,
            "chamber" => HeaterKind::Chamber,
            _ => HeaterKind::Other,
        };
        let designator = found.designator.as_ref().map_or_else(
            || if kind == HeaterKind::Bed { "B".into() } else { "T".into() },
            |v| v.value.clone(),
        );
        definition.peripherals.push(PeripheralDefinition::Heater(HeaterDefinition {
            peripheral_id: found.name.clone(),
            name: found.name.clone(),
            attached_to: None,
            config_name: found.name.clone(),
            kind,
            designator,
            tool_id: found.tool_id.as_ref().and_then(|v| u8::try_from(v.value).ok()),
            heater_pin,
            sensor_channel,
            max_temp_c: found.max_temp.as_ref().map_or(300.0, |v| v.value),
            thermal: ThermalModelParameters::defaults_for(kind),
        }));
    }
    Ok(())
}

fn first_mount(definition: &MachineDefinition) -> String {
    definition.tools.first().map_or_else(String::new, |m| m.mount_id.clone())
}

fn extruders(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    for found in config.extruders.iter().filter(|e| e.enable.value) {
        let tool = u8::try_from(found.tool_id.value).ok().filter(|t| *t < 3).ok_or_else(|| {
            ImportError::Value { what: "tool_id".into(), value: found.tool_id.value.to_string() }
        })?;
        let hotends: Vec<&HeaterDefinition> = definition
            .peripherals
            .iter()
            .filter_map(|p| match p {
                PeripheralDefinition::Heater(h) if h.kind == HeaterKind::Hotend => Some(h),
                _ => None,
            })
            .collect();
        let hotend = hotends
            .iter()
            .find(|h| h.tool_id == Some(tool))
            .or_else(|| hotends.first())
            .map(|h| h.peripheral_id.clone());
        let id = format!("extruder_{tool}");
        let Some(hotend) = hotend else {
            let path = format!("/peripherals/{id}");
            note(definition, path, FieldOrigin::Defaulted, "left out: no hot end heater");
            continue;
        };
        let actuator = ActuatorId(3 + tool);
        let steps = config.actuators.iter().find(|a| a.index == actuator.0).map(|a| a.steps_per_mm.value);
        definition.actuators.push(ActuatorBinding {
            board: None,
            actuator,
            role: ActuatorRole::Extruder { extruder_id: id.clone() },
            steps_per_unit: steps,
            direction_sign: 1,
            unit: ActuatorUnit::default(),
            gear_ratio: 1.0,
        });
        let mount = first_mount(definition);
        definition.peripherals.push(PeripheralDefinition::Extruder(ExtruderDefinition {
            peripheral_id: id.clone(),
            name: found.name.clone(),
            attached_to: None,
            actuator,
            filament_diameter_mm: found.filament_diameter.as_ref().map_or(1.75, |v| v.value),
            nozzle_diameter_mm: 0.4,
            hotend,
            min_extrusion_temp_c: 170.0,
            spool: SpoolDefinition { length_mm: 330_000.0, material: "pla".into(), density_g_cm3: 1.24 },
            tool_mount: mount.clone(),
            retraction_detection_mm: 0.3,
        }));
        note(definition, format!("/peripherals/{id}"), FieldOrigin::Defaulted, "nozzle 0.4 mm, PLA spool");
        if !definition.processes.iter().any(|p| p.process == ProcessKind::Extrusion) {
            definition
                .processes
                .push(ProcessSelection { process: ProcessKind::Extrusion, tool_mount: Some(mount) });
        }
    }
    Ok(())
}

fn laser(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    let Some(found) = config.laser.as_ref().filter(|l| l.enable.value) else { return Ok(()) };
    let Some(output) = pin("pwm_pin", Some(&found.pwm_pin))? else { return Ok(()) };
    let mount = first_mount(definition);
    definition.peripherals.push(PeripheralDefinition::Laser(LaserDefinition {
        peripheral_id: "laser".into(),
        name: "Laser".into(),
        attached_to: None,
        enable_pin: pin("ttl_pin", found.ttl_pin.as_ref())?,
        power_source: LaserPowerSource::Pwm { pin: output, frequency_hz_hint: None },
        max_power_w: 5.0,
        spot_diameter_mm: 0.1,
        wavelength_nm: 450.0,
        tool_mount: mount.clone(),
        focus_distance_mm: None,
        safety_interlock: None,
        fall_policy: crate::definition::FallPolicy::default(),
    }));
    note(definition, "/peripherals/laser".into(), FieldOrigin::Defaulted, "5 W, 0.1 mm spot, 450 nm");
    definition.processes.push(ProcessSelection { process: ProcessKind::Laser, tool_mount: Some(mount) });
    Ok(())
}

fn probe(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    let Some(found) = config.zprobe.as_ref().filter(|p| p.enable.value) else { return Ok(()) };
    let Some(pin) = pin("probe_pin", found.probe_pin.as_ref())? else { return Ok(()) };
    let mount = first_mount(definition);
    let input: InputId = typed("input id", "probe")?;
    definition.inputs.push(InputDefinition {
        input_id: input.clone(),
        pin,
        active_level: true,
        latency_us: None,
        kind: InputKind::Probe { probe_id: "touch_probe".into() },
    });
    definition.probes.push(ProbeDefinition {
        probe_id: "touch_probe".into(),
        kind: ProbeKind::Mechanical,
        input,
        tip: ProbeTip::Sphere { radius: 1.0 },
        attached_to: mount.clone(),
        tool_length_gauge_offset_mm: None,
        trigger_travel_mm: 0.0,
        deploy_pin: None,
        repeatability_mm: 0.0,
        overtravel_mm: 2.0,
        debounce_us: 0,
    });
    note(definition, "/probes/0".into(), FieldOrigin::Defaulted, "mechanical probe with a 1 mm ball tip");
    definition.processes.push(ProcessSelection { process: ProcessKind::Probing, tool_mount: Some(mount) });
    Ok(())
}

/// One relay per switch output no other imported peripheral uses.
fn relays(config: &BoardConfig, definition: &mut MachineDefinition) -> Result<(), ImportError> {
    for found in config.switches.iter().filter(|s| s.enable.value) {
        let Some(output) = pin("output_pin", found.output_pin.as_ref())? else { continue };
        definition.peripherals.push(PeripheralDefinition::Relay(RelayDefinition {
            peripheral_id: format!("switch_{}", found.name),
            name: found.name.clone(),
            attached_to: None,
            output_pin: output,
            purpose: RelayPurpose::Other,
        }));
    }
    Ok(())
}

/// A board module the definition can take over from `config.ini`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Module<'a> {
    Laser,
    Probe,
    /// By instance name.
    Extruder(&'a str),
    /// By instance name.
    Switch(&'a str),
}

/// The JSON merge patch that adds `module` to `definition`; `None` when it cannot be added by itself (an
/// extruder without a hot end, an actuator or id already taken).
pub(crate) fn module_addition(
    config: &BoardConfig,
    definition: &MachineDefinition,
    module: Module<'_>,
) -> Option<serde_json::Value> {
    let mut config = config.clone();
    let mut added = definition.clone();
    let kind = match module {
        Module::Laser => {
            laser(&config, &mut added).ok()?;
            Some("laser")
        }
        Module::Probe => {
            probe(&config, &mut added).ok()?;
            Some("probe_tip")
        }
        Module::Extruder(name) => {
            config.extruders.retain(|e| e.name == name);
            extruders(&config, &mut added).ok()?;
            Some("extruder")
        }
        Module::Switch(name) => {
            config.switches.retain(|s| s.name == name);
            relays(&config, &mut added).ok()?;
            None
        }
    };
    if added.peripherals.len() == definition.peripherals.len()
        && added.probes.len() == definition.probes.len()
    {
        return None;
    }
    if let (Some(kind), Some(mount)) = (kind, added.tools.first_mut()) {
        let kind: ToolKind = typed("tool kind", kind).ok()?;
        if !mount.accepts.contains(&kind) {
            mount.accepts.push(kind);
        }
    }
    let ids: Vec<&str> = added.peripherals.iter().map(PeripheralDefinition::peripheral_id).collect();
    let actuators: Vec<ActuatorId> = added.actuators.iter().map(|a| a.actuator).collect();
    let is_taken = ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
        || actuators.iter().enumerate().any(|(i, a)| actuators[..i].contains(a));
    if is_taken {
        return None;
    }
    // A merge patch replaces whole arrays: send every top-level field that differs.
    let (before, after) = (serde_json::to_value(definition).ok()?, serde_json::to_value(&added).ok()?);
    let changed = after
        .as_object()?
        .iter()
        .filter(|(key, value)| key.as_str() != "field_notes" && before.get(key.as_str()) != Some(*value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Some(serde_json::Value::Object(changed))
}

/// The mounts accept what was imported; the template's loaded tool stays only when it still fits.
fn tool_mounts(definition: &mut MachineDefinition) -> Result<(), ImportError> {
    let has_extruder = definition.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::Extruder(_)));
    let has_laser = definition.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::Laser(_)));
    let mut accepts: Vec<&str> = Vec::new();
    if has_extruder {
        accepts.push("extruder");
    }
    if has_laser {
        accepts.push("laser");
    }
    if !definition.probes.is_empty() {
        accepts.push("probe_tip");
    }
    for mount in definition.tools.iter_mut().take(1) {
        mount.accepts =
            accepts.iter().map(|k| typed::<ToolKind>("tool kind", k)).collect::<Result<_, _>>()?;
        mount.default_tool = if has_extruder { Some(typed("tool id", "nozzle_0_4")?) } else { None };
    }
    Ok(())
}
