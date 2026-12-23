//! What the definition needs from `config.ini` (spec 08 8.9.1: `CFG_E001`..`CFG_E003`, `CFG_E008`..`CFG_E012`,
//! `CFG_E015`).
use super::rules::Ctx;
use super::snippets::{add_block, add_blocks, generated, set_keys};
use super::{Subject, Suggestion};
use crate::definition::{
    ActuatorRole, HeaterDefinition, InputKind, LaserPowerSource, PeripheralDefinition, PinRef,
    SpindleSpeedSource, ToolChangerDefinition,
};
use crate::smoothie::{
    arm::expected_arm, firmware_bool, generate::instance_name, pin_identity, pin_uses, BoardConfig,
    ConfigDocument,
};
use crate::validate::validate;

/// `CFG_E015`: the definition's own structural errors.
pub(super) fn definition_errors(ctx: &mut Ctx<'_>) {
    for finding in validate(ctx.definition, &[]) {
        if finding.severity == crate::finding::FindingSeverity::Error {
            ctx.error(
                "CFG_E015",
                Subject::ConfigKey {
                    section: "definition".into(),
                    instance: Some(finding.code.clone()),
                    key: finding.path.clone(),
                },
                "Definition not valid",
                finding.message,
            );
        }
    }
}

pub(super) fn check(ctx: &mut Ctx<'_>, document: &ConfigDocument, config: &BoardConfig) {
    let definition = ctx.definition;
    for peripheral in &definition.peripherals {
        match peripheral {
            PeripheralDefinition::Laser(laser) => {
                if let LaserPowerSource::Pwm { pin, .. } = &laser.power_source {
                    let enabled = config
                        .laser
                        .as_ref()
                        .is_some_and(|l| l.enable.value && pin_identity(&l.pwm_pin.value).is_some());
                    if ctx.on_board(pin.board.as_ref()) && !enabled {
                        missing(
                            ctx,
                            "CFG_E001",
                            &laser.peripheral_id,
                            "[laser] is not enabled with a pwm_pin",
                        );
                        add_block(ctx, document, "laser", None);
                        remove(ctx, &laser.peripheral_id);
                    }
                }
            }
            PeripheralDefinition::Spindle(spindle) => {
                let pwm = match &spindle.speed_source {
                    SpindleSpeedSource::Pwm { pin, .. } => {
                        Some((pin, format!("{}_pwm", spindle.peripheral_id)))
                    }
                    _ => None,
                };
                let enable = spindle.enable_pin.as_ref().map(|pin| (pin, spindle.peripheral_id.clone()));
                let direction =
                    spindle.direction_pin.as_ref().map(|pin| (pin, format!("{}_dir", spindle.peripheral_id)));
                let dry: Vec<(&PinRef, String)> = enable
                    .into_iter()
                    .chain(pwm)
                    .chain(direction)
                    .filter(|(pin, _)| ctx.on_board(pin.board.as_ref()) && !is_output(config, pin))
                    .collect();
                if !dry.is_empty() {
                    let pins: Vec<&str> = dry.iter().map(|(pin, _)| pin.pin.as_str()).collect();
                    let why = format!("no enabled [switch] drives its pin {}", pins.join(", "));
                    missing(ctx, "CFG_E002", &spindle.peripheral_id, &why);
                    let names: Vec<String> = dry.iter().map(|(_, id)| instance_name(id)).collect();
                    let blocks: Vec<&str> = names.iter().map(String::as_str).collect();
                    add_blocks(ctx, document, "switch", &blocks);
                    remove(ctx, &spindle.peripheral_id);
                }
            }
            PeripheralDefinition::Extruder(extruder) => {
                let index = extruder.actuator.0;
                let Some(tool) = index.checked_sub(3) else { continue };
                let instance =
                    config.extruders.iter().any(|e| e.enable.value && e.tool_id.value == i64::from(tool));
                let bound_here = definition
                    .actuators
                    .iter()
                    .any(|a| a.actuator.0 == index && ctx.on_board(a.board.as_ref()));
                if bound_here && !(instance && config.actuator(index).is_some()) {
                    let why = format!("needs [extruder] with tool_id {tool} and actuator {index}");
                    missing(ctx, "CFG_E003", &extruder.peripheral_id, &why);
                    let name = instance_name(&extruder.peripheral_id);
                    add_block(ctx, document, "extruder", Some(&name));
                    remove(ctx, &extruder.peripheral_id);
                }
            }
            PeripheralDefinition::Heater(heater) => heater_block(ctx, document, config, heater),
            PeripheralDefinition::ToolChanger(changer) => tool_changer(ctx, document, config, changer),
            _ => {}
        }
    }
    extruder_actuator_conflicts(ctx, config);
    probes(ctx, document, config);
    for input in &ctx.definition.inputs {
        if !matches!(input.kind, InputKind::ServoAlarm { .. }) || !ctx.on_board(input.pin.board.as_ref()) {
            continue;
        }
        let flag = |key| document.value("kill button", key).map(|v| firmware_bool(&v.value));
        let pin = format!("{}!", input.pin.pin);
        if flag("enable") != Some(true)
            || flag("toggle_enable") != Some(true)
            || flag("unkill_enable") != Some(false)
            || document.value("kill button", "pin").is_none_or(|v| v.value != pin)
        {
            ctx.error("CFG_E008", Subject::Pin { id: input.pin.pin.clone() },
                "Servo fault line missing or misconfigured",
                format!("Configure [kill button] with pin = {pin}, enable = true, toggle_enable = true and unkill_enable = false"));
        }
    }
    pin_collisions(ctx, document);
    kinematic_parameters(ctx, document);
}

fn extruder_actuator_conflicts(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    for binding in &ctx.definition.actuators {
        if !ctx.on_board(binding.board.as_ref()) || matches!(binding.role, ActuatorRole::Extruder { .. }) {
            continue;
        }
        let id = binding.actuator.0;
        let Some(tool) = id.checked_sub(3) else { continue };
        let Some(extruder) = config
            .extruders
            .iter()
            .find(|entry| entry.enable.value && entry.tool_id.value == i64::from(tool))
        else {
            continue;
        };
        ctx.error(
            "CFG_E003",
            Subject::Actuator { id },
            "Firmware extruder shares a machine actuator",
            format!("Enabled extruder {} uses tool {tool}, which drives actuator {id} already assigned to another role in the machine", extruder.name),
        );
        ctx.at(
            "config.ini",
            Some("extruder"),
            Some(&format!("{}.tool_id", extruder.name)),
            extruder.tool_id.line,
        );
    }
}

fn missing(ctx: &mut Ctx<'_>, code: &'static str, id: &str, why: &str) {
    ctx.error(
        code,
        Subject::Peripheral { id: id.to_owned() },
        "Peripheral not configured",
        format!("The definition's {id}: {why}"),
    );
}

fn remove(ctx: &mut Ctx<'_>, id: &str) {
    ctx.suggest(Suggestion::RemovePeripheral { id: id.to_owned() });
}

/// `pin` is the `output_pin` of an enabled switch.
pub(super) fn is_output(config: &BoardConfig, pin: &PinRef) -> bool {
    let wanted = pin_identity(&pin.pin);
    config
        .switches
        .iter()
        .filter(|s| s.enable.value)
        .any(|s| s.output_pin.as_ref().is_some_and(|p| pin_identity(&p.value) == wanted))
}

fn heater_block(
    ctx: &mut Ctx<'_>,
    document: &ConfigDocument,
    config: &BoardConfig,
    heater: &HeaterDefinition,
) {
    let configured = config.temperature_control(&heater.config_name).is_some_and(|t| t.enable.value);
    if ctx.on_board(heater.heater_pin.board.as_ref()) && !configured {
        let why = format!("no enabled [temperature control] instance {}", heater.config_name);
        missing(ctx, "CFG_E012", &heater.peripheral_id, &why);
        add_block(ctx, document, "temperature control", Some(&heater.config_name));
        remove(ctx, &heater.peripheral_id);
    }
}

fn tool_changer(
    ctx: &mut Ctx<'_>,
    document: &ConfigDocument,
    config: &BoardConfig,
    changer: &ToolChangerDefinition,
) {
    let here = |pin: &&PinRef| ctx.on_board(pin.board.as_ref());
    let drawbar = changer.drawbar_pin.as_ref().filter(here).filter(|p| !is_output(config, p));
    let mut gaps = Vec::new();
    let mut names = Vec::new();
    if let Some(pin) = drawbar {
        gaps.push(format!("no [switch] drives the drawbar pin {}", pin.pin));
        names.push(instance_name(&format!("{}_drawbar", changer.peripheral_id)));
    }
    for (suffix, pin, _) in changer.feedback_pins(&ctx.definition.inputs) {
        if !here(&pin) {
            continue;
        }
        let wanted = pin_identity(&pin.pin);
        let connected = config.switches.iter().filter(|s| s.enable.value).any(|s| {
            s.input_pin.as_ref().is_some_and(|i| pin_identity(&i.value) == wanted)
        });
        if !connected {
            gaps.push(format!("no [switch] reads {suffix} on pin {}", pin.pin));
            names.push(instance_name(&format!("{}_{suffix}", changer.peripheral_id)));
        }
    }
    if gaps.is_empty() {
        return;
    }
    missing(ctx, "CFG_E010", &changer.peripheral_id, &gaps.join("; "));
    let blocks: Vec<&str> = names.iter().map(String::as_str).collect();
    add_blocks(ctx, document, "switch", &blocks);
    remove(ctx, &changer.peripheral_id);
}

fn probes(ctx: &mut Ctx<'_>, document: &ConfigDocument, config: &BoardConfig) {
    if config.zprobe.as_ref().is_some_and(|z| z.enable.value) {
        return;
    }
    let definition = ctx.definition;
    for probe in &definition.probes {
        let here =
            definition.inputs.iter().any(|i| i.input_id == probe.input && ctx.on_board(i.pin.board.as_ref()));
        if here {
            missing(ctx, "CFG_E009", &probe.probe_id, "[zprobe] is not enabled");
            add_block(ctx, document, "zprobe", None);
        }
    }
}

/// The definition's pins on this board with the config sections allowed to use each.
fn definition_pins(ctx: &Ctx<'_>) -> Vec<(String, &'static [&'static str])> {
    const SWITCH: &[&str] = &["switch"];
    let mut pins: Vec<(&PinRef, &'static [&'static str])> = Vec::new();
    for peripheral in &ctx.definition.peripherals {
        match peripheral {
            PeripheralDefinition::Laser(l) => {
                if let LaserPowerSource::Pwm { pin, .. } = &l.power_source {
                    pins.push((pin, &["laser"]));
                }
                pins.extend(l.enable_pin.iter().map(|p| (p, &["laser"][..])));
            }
            PeripheralDefinition::Spindle(s) => {
                pins.extend(s.enable_pin.iter().chain(&s.direction_pin).map(|p| (p, SWITCH)));
                if let SpindleSpeedSource::Pwm { pin, .. } = &s.speed_source {
                    pins.push((pin, SWITCH));
                }
            }
            PeripheralDefinition::Heater(h) => pins.push((&h.heater_pin, &["temperature control"])),
            PeripheralDefinition::Fan(f) => pins.push((&f.pwm_pin, SWITCH)),
            PeripheralDefinition::Relay(r) => pins.push((&r.output_pin, SWITCH)),
            PeripheralDefinition::Servo(s) => pins.push((&s.pwm_pin, SWITCH)),
            PeripheralDefinition::ToolChanger(c) => {
                pins.extend(c.drawbar_pin.iter().map(|p| (p, SWITCH)));
                pins.extend(c.tool_present_input.iter().map(|p| (p, SWITCH)));
            }
            _ => {}
        }
    }
    for input in &ctx.definition.inputs {
        let allowed: &[&str] = match input.kind {
            InputKind::Endstop { .. } => &["endstops"],
            InputKind::Probe { .. } => &["zprobe"],
            InputKind::ToolPresent { .. } | InputKind::ToolClamped { .. } => SWITCH,
            InputKind::ServoAlarm { .. } => &["kill button"],
            _ => continue,
        };
        pins.push((&input.pin, allowed));
    }
    pins.into_iter()
        .filter(|(pin, _)| ctx.on_board(pin.board.as_ref()))
        .filter_map(|(pin, allowed)| Some((pin_identity(&pin.pin)?, allowed)))
        .collect()
}

/// `CFG_E008`: a pin of the definition that only other modules use.
fn pin_collisions(ctx: &mut Ctx<'_>, document: &ConfigDocument) {
    let uses = pin_uses(document);
    for (pin, allowed) in definition_pins(ctx) {
        let mine: Vec<_> = uses.iter().filter(|u| u.pin == pin).collect();
        let expected = mine.iter().any(|u| allowed.iter().any(|s| u.section.starts_with(s)));
        let Some(other) = mine.first().filter(|_| !expected) else { continue };
        ctx.error(
            "CFG_E008",
            Subject::Pin { id: pin.clone() },
            "Pin used by another module",
            format!(
                "The definition uses {pin} for [{}], but config.ini gives it to [{}] {}",
                allowed.join("] or ["),
                other.section,
                other.key
            ),
        );
    }
}

/// `CFG_E011`: the arm solution's parameters differ from the definition by more than 0.01.
fn kinematic_parameters(ctx: &mut Ctx<'_>, document: &ConfigDocument) {
    let Some(expected) = expected_arm(&ctx.definition.kinematics) else { return };
    let Some((section, keys)) = expected.section else { return };
    // Another arm solution is `CFG_E004`; its parameters are not compared.
    let Some(source) = generated(ctx) else { return };
    if source.value("motion control", "arm_solution").map(|v| v.value)
        != document.value("motion control", "arm_solution").map(|v| v.value)
    {
        return;
    }
    let differing: Vec<(String, String)> = keys
        .into_iter()
        .filter(|(key, value)| {
            if key == "delta_mirror_xy" {
                let mirror_xy = document.value(section, key).is_none_or(|v| firmware_bool(&v.value));
                return mirror_xy != firmware_bool(value);
            }
            let wanted: f64 = value.parse().unwrap_or_default();
            match document.value(section, key) {
                Some(found) => found.value.parse::<f64>().map_or(true, |f| (f - wanted).abs() > 0.01),
                None => wanted.abs() > 0.01,
            }
        })
        .collect();
    if differing.is_empty() {
        return;
    }
    let names: Vec<&str> = differing.iter().map(|(k, _)| k.as_str()).collect();
    ctx.error(
        "CFG_E011",
        Subject::Kinematics,
        "Kinematic parameters differ",
        format!("[{section}] {} differ from the definition", names.join(", ")),
    );
    set_keys(ctx, document, format!("Set the [{section}] parameters"), section, &differing);
}
