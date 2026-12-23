//! Spec 08 8.9.2 and 8.9.3: things that simulate but are probably not intended, and facts.
use super::peripherals::is_output;
use super::rules::{override_active, Ctx};
use super::snippets::set_keys;
use super::{BoardInputs, Subject, Suggestion};
use crate::config_import::{module_addition, Module};
use crate::definition::{InputKind, PeripheralDefinition, ProcessKind, SensorKind, SpindleSpeedSource};
use crate::finding::FindingSeverity;
use crate::smoothie::{arm::expected_arm, pin_identity, pin_uses, BoardConfig, ConfigDocument};

/// Workpiece pitch assumed by `CFG_W032` (the checker has no session), times the spec's factor of ten.
const COARSE_STEP_MM: f64 = 1.0;

pub(super) fn check(
    ctx: &mut Ctx<'_>,
    inputs: &BoardInputs<'_>,
    document: &ConfigDocument,
    config: &BoardConfig,
) {
    file_warnings(ctx, document);
    unmodelled(ctx, config);
    values(ctx, config);
    switches(ctx, config);
    inputs_read(ctx, document);
    corexz_homing(ctx);
    network(ctx, document, config);
    if !config.ignored_sections.is_empty() {
        ctx.push(
            "CFG_I002",
            FindingSeverity::Info,
            Subject::File { id: "config.ini".into() },
            "Ignored sections",
            format!(
                "{} sections are not read by the bench: {}",
                config.ignored_sections.len(),
                config.ignored_sections.join(", ")
            ),
        );
    }
    if override_active(inputs, config) {
        ctx.push(
            "CFG_I006",
            FindingSeverity::Info,
            Subject::File { id: "config-override".into() },
            "config-override active",
            "config-override values (for example M92) override config.ini at boot".into(),
        );
    }
}

/// `CFG_W003` and `CFG_W004`: the parser's duplicate diagnostics.
fn file_warnings(ctx: &mut Ctx<'_>, document: &ConfigDocument) {
    for (parser, code, title) in
        [("CFG_P003", "CFG_W003", "Duplicate key"), ("CFG_P008", "CFG_W004", "Duplicate section")]
    {
        for diagnostic in document.diagnostics_with(parser) {
            ctx.warning(
                code,
                Subject::ConfigKey {
                    section: "line".into(),
                    instance: None,
                    key: diagnostic.line.to_string(),
                },
                title,
                diagnostic.message.clone(),
            );
            ctx.at("config.ini", None, None, Some(diagnostic.line));
        }
    }
}

fn module(ctx: &mut Ctx<'_>, code: &'static str, id: &str, title: &str, message: String) {
    ctx.warning(code, Subject::Module { id: id.to_owned() }, title, message);
}

/// The last finding: suggests adding the module to the machine, when it can be added by itself.
fn offer(ctx: &mut Ctx<'_>, config: &BoardConfig, wanted: Module<'_>, description: &str) {
    if let Some(patch) = module_addition(config, ctx.definition, wanted) {
        ctx.suggest(Suggestion::AddPeripheral { description: description.to_owned(), patch });
    }
}

/// `CFG_W001`, `CFG_W002`, `CFG_W005`: board facts the definition does not model.
fn unmodelled(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    let definition = ctx.definition;
    let has = |wanted: fn(&PeripheralDefinition) -> bool| definition.peripherals.iter().any(wanted);
    let title = "Module not in the machine";
    if let Some(laser) = config.laser.as_ref().filter(|l| l.enable.value) {
        if pin_identity(&laser.pwm_pin.value).is_none() {
            module(
                ctx,
                "CFG_W005",
                "laser",
                "Laser without a pin",
                "[laser] is enabled with pwm_pin = nc".into(),
            );
        } else if !has(|p| matches!(p, PeripheralDefinition::Laser(_))) {
            module(ctx, "CFG_W001", "laser", title, "[laser] is enabled; its activity is unmodelled".into());
            offer(ctx, config, Module::Laser, "Add a laser");
        }
    }
    if config.zprobe.as_ref().is_some_and(|z| z.enable.value) && definition.probes.is_empty() {
        module(ctx, "CFG_W001", "zprobe", title, "[zprobe] is enabled and the machine has no probe".into());
        offer(ctx, config, Module::Probe, "Add a touch probe");
    }
    for extruder in config.extruders.iter().filter(|e| e.enable.value) {
        let modelled = definition.peripherals.iter().any(|p| match p {
            PeripheralDefinition::Extruder(e) => i64::from(e.actuator.0) == 3 + extruder.tool_id.value,
            _ => false,
        });
        if !modelled {
            let message = format!("[extruder] {} has no extruder in the machine", extruder.name);
            module(ctx, "CFG_W001", &format!("extruder.{}", extruder.name), title, message);
            offer(ctx, config, Module::Extruder(&extruder.name), "Add the extruder");
        }
    }
    for actuator in &config.actuators {
        let bound = definition
            .actuators
            .iter()
            .any(|a| a.actuator.0 == actuator.index && ctx.on_board(a.board.as_ref()));
        if !bound {
            ctx.warning(
                "CFG_W002",
                Subject::Actuator { id: actuator.index },
                "Actuator not bound",
                format!("[actuator] {} drives nothing in the machine", actuator.name),
            );
        }
    }
}

/// `CFG_W006`..`CFG_W010`, `CFG_W031`, `CFG_W032`: values that disagree.
fn values(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    let definition = ctx.definition;
    for peripheral in &definition.peripherals {
        match peripheral {
            PeripheralDefinition::Spindle(spindle) => {
                let SpindleSpeedSource::Pwm { pin, .. } = &spindle.speed_source else { continue };
                let wanted = pin_identity(&pin.pin);
                let digital = config.switches.iter().filter(|s| s.enable.value).any(|s| {
                    s.output_pin.as_ref().is_some_and(|p| pin_identity(&p.value) == wanted)
                        && s.output_type.as_ref().is_some_and(|t| t.value == "digital")
                });
                if digital {
                    module(
                        ctx,
                        "CFG_W006",
                        &spindle.peripheral_id,
                        "Spindle speed fixed",
                        "the spindle expects PWM speed but its switch is digital".into(),
                    );
                }
            }
            PeripheralDefinition::Heater(heater) => {
                let max = config.temperature_control(&heater.config_name).and_then(|t| t.max_temp.as_ref());
                if let Some(max) = max.filter(|m| m.value < heater.max_temp_c) {
                    let message = format!(
                        "max_temp {} is below the machine heater's {} C",
                        max.value, heater.max_temp_c
                    );
                    module(ctx, "CFG_W009", &heater.peripheral_id, "Temperature limit lower", message);
                }
            }
            PeripheralDefinition::Extruder(extruder) => {
                let configured = config
                    .extruders
                    .iter()
                    .find(|e| i64::from(extruder.actuator.0) == 3 + e.tool_id.value)
                    .and_then(|e| e.filament_diameter.as_ref())
                    .filter(|d| d.value > 0.0);
                if let Some(d) = configured.filter(|d| (d.value - extruder.filament_diameter_mm).abs() > 0.05)
                {
                    let message = format!(
                        "filament_diameter {} differs from the machine's {}",
                        d.value, extruder.filament_diameter_mm
                    );
                    module(ctx, "CFG_W010", &extruder.peripheral_id, "Filament diameter differs", message);
                }
            }
            _ => {}
        }
    }
    for endstop in &definition.endstops {
        let Some(instance) = endstop.config_instance.as_deref() else { continue };
        let Some(input) = definition.inputs.iter().find(|i| i.input_id == endstop.input) else { continue };
        if !ctx.on_board(input.pin.board.as_ref()) {
            continue;
        }
        let subject = || Subject::Axis { id: endstop.axis.0.to_string() };
        let Some(configured) = config.endstops.instance(instance).filter(|e| e.enable.value) else {
            let message = format!("[endstops] {instance} is not enabled");
            ctx.warning("CFG_W007", subject(), "Endstop not configured", message);
            continue;
        };
        if let Some(pin) = &configured.pin {
            // `!` inverts the level the firmware reads.
            if pin_identity(&pin.value) == pin_identity(&input.pin.pin)
                && pin.value.contains('!') == input.active_level
            {
                let message = format!("{instance}.pin {} and the input's active level disagree", pin.value);
                ctx.warning("CFG_W041", subject(), "Endstop polarity differs", message);
            }
        }
        let travel = endstop.homing_travel(definition);
        if let (Some(travel), Some(max)) = (travel, &configured.max_travel) {
            let margin = crate::smoothie::generate::HOMING_MARGIN_MM;
            if max.value < travel - 1.0 || max.value > travel + margin + 1.0 {
                let message = format!("max_travel {} differs from the axis travel {travel}", max.value);
                ctx.warning("CFG_W008", subject(), "Travel differs", message);
            }
        }
    }
    let extrudes = definition.processes.iter().any(|p| p.process == ProcessKind::Extrusion);
    if extrudes && !definition.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::Heater(_))) {
        module(ctx, "CFG_W031", "heater", "No heater", "the machine extrudes but has no heater".into());
    }
    for actuator in &config.actuators {
        let steps = actuator.steps_per_mm.value;
        if steps > 0.0 && 1.0 / steps > COARSE_STEP_MM {
            ctx.warning(
                "CFG_W032",
                Subject::Actuator { id: actuator.index },
                "Coarse steps",
                format!("{steps} steps/mm moves {} mm per step", 1.0 / steps),
            );
        }
    }
}

/// `CFG_W011`, `CFG_W012`, `CFG_W030`.
fn switches(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    let definition = ctx.definition;
    let bound: Vec<String> = definition
        .peripherals
        .iter()
        .flat_map(|p| match p {
            PeripheralDefinition::Spindle(s) => {
                let pwm = match &s.speed_source {
                    SpindleSpeedSource::Pwm { pin, .. } => Some(pin),
                    _ => None,
                };
                s.enable_pin.iter().chain(&s.direction_pin).chain(pwm).collect()
            }
            PeripheralDefinition::Fan(f) => vec![&f.pwm_pin],
            PeripheralDefinition::Relay(r) => vec![&r.output_pin],
            PeripheralDefinition::Servo(s) => vec![&s.pwm_pin],
            PeripheralDefinition::ToolChanger(c) => c.drawbar_pin.iter().collect(),
            PeripheralDefinition::Gripper(g) => g.vacuum_pin.iter().chain(&g.valve_pin).collect(),
            PeripheralDefinition::Feeder(f) => f.advance_pin.iter().collect(),
            _ => Vec::new(),
        })
        .filter_map(|pin| pin_identity(&pin.pin))
        .collect();
    let has_changer =
        definition.peripherals.iter().any(|p| matches!(p, PeripheralDefinition::ToolChanger(_)));
    for switch in config.switches.iter().filter(|s| s.enable.value) {
        let id = format!("switch.{}", switch.name);
        let output = switch.output_pin.as_ref().and_then(|p| pin_identity(&p.value));
        if output.is_some_and(|pin| !bound.contains(&pin)) {
            let message = format!("[switch] {} drives nothing in the machine", switch.name);
            module(ctx, "CFG_W011", &id, "Switch not in the machine", message);
            offer(ctx, config, Module::Switch(&switch.name), "Add it as a relay");
        }
        if !has_changer && (switch.name.contains("drawbar") || switch.name.contains("atc")) {
            let message = format!("[switch] {} looks like a tool changer; the machine has none", switch.name);
            module(ctx, "CFG_W030", &id, "No tool changer", message);
        }
    }
    for peripheral in &definition.peripherals {
        match peripheral {
            PeripheralDefinition::Relay(r)
                if format!("{:?}", r.purpose) == "Lights"
                    && ctx.on_board(r.output_pin.board.as_ref())
                    && !is_output(config, &r.output_pin) =>
            {
                module(
                    ctx,
                    "CFG_W012",
                    &r.peripheral_id,
                    "Light without a switch",
                    "no [switch] drives this light".into(),
                );
            }
            PeripheralDefinition::Sensor(s) if s.kind == SensorKind::DoorSwitch => {
                let read = definition.inputs.iter().find(|i| i.input_id == s.input).is_none_or(|input| {
                    let wanted = pin_identity(&input.pin.pin);
                    config
                        .switches
                        .iter()
                        .filter(|w| w.enable.value)
                        .any(|w| w.input_pin.as_ref().is_some_and(|p| pin_identity(&p.value) == wanted))
                });
                if !read {
                    module(
                        ctx,
                        "CFG_W012",
                        &s.peripheral_id,
                        "Door without a switch",
                        "no [switch] reads this door sensor".into(),
                    );
                }
            }
            _ => {}
        }
    }
}

/// `CFG_W042`: an input on a pin the firmware does not read (endstops and probes are `CFG_E020`).
fn inputs_read(ctx: &mut Ctx<'_>, document: &ConfigDocument) {
    let uses = pin_uses(document);
    for input in &ctx.definition.inputs {
        if matches!(input.kind, InputKind::Endstop { .. } | InputKind::Probe { .. })
            || !ctx.on_board(input.pin.board.as_ref())
        {
            continue;
        }
        let Some(pin) = pin_identity(&input.pin.pin) else { continue };
        let read = uses
            .iter()
            .any(|u| u.pin == pin && (!u.section.starts_with("switch") || u.key.ends_with("input_pin")));
        if !read {
            let message = format!("input {} on {pin} is not read by any module", input.input_id.as_str());
            ctx.warning("CFG_W042", Subject::Pin { id: pin }, "Input not read", message);
        }
    }
}

/// `CFG_W043`: the firmware watches an axis endstop only while the motor of the same index moves. On `corexz`
/// the Y and Z axes drive different motor indices, so a homing cycle ends in "Homing cycle failed".
fn corexz_homing(ctx: &mut Ctx<'_>) {
    let corexz = expected_arm(&ctx.definition.kinematics).is_some_and(|arm| arm.arm_solution == "corexz");
    if corexz && !ctx.definition.endstops.is_empty() {
        module(
            ctx,
            "CFG_W043",
            "endstops",
            "CoreXZ homing is not supported by the firmware",
            "the pinned firmware cannot home a corexz machine with endstops: homing ends in an error".into(),
        );
    }
}

/// `CFG_W015`.
fn network(ctx: &mut Ctx<'_>, document: &ConfigDocument, config: &BoardConfig) {
    let on = |value: Option<&crate::smoothie::Valued<bool>>| value.is_some_and(|v| v.value);
    if on(config.network.enable.as_ref()) && on(config.network.webserver_enable.as_ref()) {
        return;
    }
    module(
        ctx,
        "CFG_W015",
        "network",
        "Board not reachable",
        "[network] enable and webserver_enable are not both true; control software cannot connect".into(),
    );
    let pairs =
        [("enable".to_owned(), "true".to_owned()), ("webserver_enable".to_owned(), "true".to_owned())];
    set_keys(ctx, document, "Enable the network and web server".into(), "network", &pairs);
}
