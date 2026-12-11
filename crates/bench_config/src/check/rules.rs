//! The rules of step 3.2b for one board (spec 08 8.9.1 to 8.9.3).
use super::{BoardInputs, ConfigInput, ConfigLocation, Finding, Subject, Suggestion};
use crate::definition::{ActuatorRole, FieldOrigin, MachineDefinition};
use crate::finding::FindingSeverity;
use crate::smoothie::{
    arm::{canonical_arm, expected_arm},
    board_heaters, check_module_policy, generate_simulation_ini, hex, pin_identity, BoardConfig,
    ConfigDocument, ConfigEdit, SimulationDocument, SIMULATED_THERMAL,
};
use bench_types::BoardId;

const CONFIG_INI: &str = "config.ini";
const SIMULATION_INI: &str = "simulation.ini";

pub(super) struct Ctx<'a> {
    pub(super) definition: &'a MachineDefinition,
    pub(super) board: &'a BoardId,
    out: Vec<Finding>,
}

impl Ctx<'_> {
    pub(super) fn push(
        &mut self,
        code: &'static str,
        severity: FindingSeverity,
        subject: Subject,
        title: &str,
        message: String,
    ) {
        self.out.push(Finding {
            finding_id: format!("{code}:{}", subject.key()),
            code,
            severity,
            board_id: Some(self.board.clone()),
            title: title.to_owned(),
            message,
            subject,
            config_location: None,
            suggestions: Vec::new(),
            acknowledgeable: severity == FindingSeverity::Warning,
            acknowledged: false,
        });
    }

    pub(super) fn error(&mut self, code: &'static str, subject: Subject, title: &str, message: String) {
        self.push(code, FindingSeverity::Error, subject, title, message);
    }

    pub(super) fn warning(&mut self, code: &'static str, subject: Subject, title: &str, message: String) {
        self.push(code, FindingSeverity::Warning, subject, title, message);
    }

    /// The last finding: attaches a location.
    pub(super) fn at(
        &mut self,
        file: &'static str,
        section: Option<&str>,
        key: Option<&str>,
        line: Option<usize>,
    ) -> &mut Self {
        if let Some(last) = self.out.last_mut() {
            last.config_location = Some(ConfigLocation {
                file,
                section: section.map(str::to_owned),
                key: key.map(str::to_owned),
                line,
            });
        }
        self
    }

    /// The last finding: adds a suggestion.
    pub(super) fn suggest(&mut self, suggestion: Suggestion) -> &mut Self {
        if let Some(last) = self.out.last_mut() {
            last.suggestions.push(suggestion);
        }
        self
    }

    /// The last finding: suggests regenerating `simulation.ini`.
    fn regenerate(&mut self) -> &mut Self {
        let board_id = self.board.clone();
        self.suggest(Suggestion::RegenerateSimulationIni { board_id })
    }

    /// The last finding: suggests restarting the board.
    fn restart(&mut self) -> &mut Self {
        let board_id = self.board.clone();
        self.suggest(Suggestion::RestartBoard { board_id })
    }

    pub(super) fn on_board(&self, board: Option<&BoardId>) -> bool {
        board.is_none_or(|b| b == self.board)
    }
}

/// Every finding of the step-3.2b rules for one board.
pub(super) fn check_board(definition: &MachineDefinition, inputs: &BoardInputs<'_>) -> Vec<Finding> {
    let mut ctx = Ctx { definition, board: inputs.board_id, out: Vec::new() };
    if inputs.declared.is_none() {
        ctx.push(
            "CFG_I001",
            FindingSeverity::Info,
            Subject::File { id: CONFIG_INI.to_owned() },
            "Checked from the files only",
            "The board has not reported Declare records (stopped or starting); the check uses the files only"
                .into(),
        );
    }
    kinematics_supported(&mut ctx);
    super::peripherals::definition_errors(&mut ctx);
    duplicate_bindings(&mut ctx);
    restart_pending(&mut ctx, inputs);
    imported_values(&mut ctx);
    if let Some(simulation) = inputs.simulation {
        foreign_sections(&mut ctx, simulation);
    }
    thermal_text(&mut ctx, inputs.simulation);
    let document = match inputs.config {
        ConfigInput::Present(document) => document,
        ConfigInput::Missing | ConfigInput::Unreadable(_) if inputs.card_empty => return ctx.out,
        ConfigInput::Missing | ConfigInput::Unreadable(_) => {
            let reason = match inputs.config {
                ConfigInput::Unreadable(reason) => format!("config.ini cannot be read: {reason}"),
                _ => "config.ini is missing on a card that is not empty".to_owned(),
            };
            ctx.error("CFG_E021", Subject::File { id: CONFIG_INI.to_owned() }, "config.ini missing", reason);
            ctx.at(CONFIG_INI, None, None, None)
                .suggest(Suggestion::GenerateConfig { board_id: inputs.board_id.clone() });
            return ctx.out;
        }
    };
    let config = BoardConfig::from_document(document);
    module_policy(&mut ctx, document);
    super::peripherals::check(&mut ctx, document, &config);
    super::warnings::check(&mut ctx, inputs, document, &config);
    arm_solution(&mut ctx, document, &config);
    actuators(&mut ctx, inputs, &config);
    input_pins(&mut ctx, &config);
    if let Some(simulation) = inputs.simulation {
        thermal_bindings(&mut ctx, document, &config, simulation);
    }
    ctx.out
}

pub(super) fn base_hash(document: &ConfigDocument) -> String {
    hex(&document.source_hash)
}

fn module_policy(ctx: &mut Ctx<'_>, document: &ConfigDocument) {
    for finding in check_module_policy(document) {
        let key = match &finding.fix {
            ConfigEdit::SetKey { key, .. } => key.clone(),
            _ => "enable".to_owned(),
        };
        ctx.error(
            finding.code,
            Subject::Module { id: finding.module.clone() },
            "Unsupported module",
            finding.message,
        );
        ctx.at(CONFIG_INI, Some(finding.section), Some(&key), Some(finding.line)).suggest(
            Suggestion::EditConfig {
                description: format!("Disable the {} module", finding.module),
                base_hash: Some(base_hash(document)),
                edits: vec![finding.fix],
            },
        );
    }
}

fn kinematics_supported(ctx: &mut Ctx<'_>) {
    if expected_arm(&ctx.definition.kinematics).is_none() {
        ctx.error(
            "CFG_E016",
            Subject::Kinematics,
            "No SmoothieV2 arm solution",
            "The definition's kinematics (polar, custom or an unrecognised linear matrix) has no SmoothieV2 arm \
             solution"
                .into(),
        );
    }
}

fn arm_solution(ctx: &mut Ctx<'_>, document: &ConfigDocument, config: &BoardConfig) {
    let Some(expected) = expected_arm(&ctx.definition.kinematics) else { return };
    let written = &config.motion.arm_solution;
    let actual = canonical_arm(&written.value);
    if actual == expected.arm_solution {
        return;
    }
    ctx.error(
        "CFG_E004",
        Subject::Kinematics,
        "Kinematics differ",
        format!(
            "config.ini runs arm_solution `{}` ({actual}) but the definition's kinematics needs `{}`",
            written.value, expected.arm_solution
        ),
    );
    ctx.at(CONFIG_INI, Some("motion control"), Some("arm_solution"), written.line).suggest(
        Suggestion::EditConfig {
            description: format!("Set arm_solution = {}", expected.arm_solution),
            base_hash: Some(base_hash(document)),
            edits: vec![ConfigEdit::SetKey {
                section: "motion control".into(),
                key: "arm_solution".into(),
                value: expected.arm_solution.into(),
            }],
        },
    );
}

fn duplicate_bindings(ctx: &mut Ctx<'_>) {
    let mut seen: Vec<u8> = Vec::new();
    let mut reported: Vec<u8> = Vec::new();
    let (definition, board) = (ctx.definition, ctx.board);
    let here = |b: Option<&BoardId>| b.is_none_or(|b| b == board);
    for binding in definition.actuators.iter().filter(|a| here(a.board.as_ref())) {
        let index = binding.actuator.0;
        if seen.contains(&index) && !reported.contains(&index) {
            reported.push(index);
            let axes: Vec<String> = definition
                .actuators
                .iter()
                .filter(|a| a.actuator.0 == index && here(a.board.as_ref()))
                .map(|a| match &a.role {
                    ActuatorRole::Motion { axis } => axis.0.to_string(),
                    other => format!("{other:?}"),
                })
                .collect();
            ctx.error(
                "CFG_E007",
                Subject::Actuator { id: index },
                "Actuator bound twice",
                format!("Actuator {index} is bound more than once on this board ({})", axes.join(", ")),
            );
        }
        seen.push(index);
    }
}

pub(super) fn override_active(inputs: &BoardInputs<'_>, config: &BoardConfig) -> bool {
    inputs.config_override.is_some() && config.general.config_override.as_ref().is_some_and(|v| v.value)
}

/// `CFG_W016`: the machine states other steps per unit than the file the firmware reads.
fn definition_steps(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    let stated: Vec<(u8, f64)> = ctx
        .definition
        .actuators
        .iter()
        .filter(|a| ctx.on_board(a.board.as_ref()))
        .filter_map(|a| a.steps_per_unit.map(|steps| (a.actuator.0, steps)))
        .collect();
    for (index, steps) in stated {
        let Some(configured) = config.actuator(index) else { continue };
        let file = configured.steps_per_mm.value;
        if (file - steps).abs() <= 1e-6 * file.abs().max(steps.abs()).max(1.0) {
            continue;
        }
        ctx.warning(
            "CFG_W016",
            Subject::Actuator { id: index },
            "Machine and config.ini disagree on steps per unit",
            format!(
                "The machine says {steps} steps per unit for {}, config.ini says {file}",
                configured.name
            ),
        );
        ctx.at(
            CONFIG_INI,
            Some("actuator"),
            Some(&format!("{}.steps_per_mm", configured.name)),
            configured.steps_per_mm.line,
        );
    }
}

fn actuators(ctx: &mut Ctx<'_>, inputs: &BoardInputs<'_>, config: &BoardConfig) {
    let declared = inputs.declared.map(|d| d.actuators.as_slice()).unwrap_or_default();
    let bound: Vec<_> = ctx.definition.actuators.iter().filter(|a| ctx.on_board(a.board.as_ref())).collect();
    for binding in bound {
        let index = binding.actuator.0;
        if config.actuator(index).is_none() && !declared.iter().any(|d| d.index == index) {
            ctx.error(
                "CFG_E006",
                Subject::Actuator { id: index },
                "Actuator not configured",
                format!(
                    "The definition binds actuator {index}, which config.ini does not configure (the firmware reads \
                     a contiguous run of [actuator] instances from alpha) and the firmware did not declare"
                ),
            );
            ctx.at(CONFIG_INI, Some("actuator"), None, None);
        }
    }
    if override_active(inputs, config) {
        return;
    }
    definition_steps(ctx, config);
    for declared in declared {
        let Some(configured) = config.actuator(declared.index) else { continue };
        let file = configured.steps_per_mm.value;
        let tolerance = 1e-6 * file.abs().max(declared.steps_per_mm.abs()).max(1.0);
        if (file - declared.steps_per_mm).abs() > tolerance {
            ctx.error(
                "CFG_E005",
                Subject::Actuator { id: declared.index },
                "Firmware runs other steps per mm",
                format!(
                    "The firmware declared {} steps/mm for {} but config.ini says {file}; it did not boot this file",
                    declared.steps_per_mm, configured.name
                ),
            );
            ctx.at(
                CONFIG_INI,
                Some("actuator"),
                Some(&format!("{}.steps_per_mm", configured.name)),
                configured.steps_per_mm.line,
            )
            .restart();
        }
    }
}

/// `CFG_E020`: an endstop or probe input of the definition is on another pin than the one the firmware reads.
fn input_pins(ctx: &mut Ctx<'_>, config: &BoardConfig) {
    let definition = ctx.definition;
    for endstop in &definition.endstops {
        let Some(instance) = endstop.config_instance.as_deref() else { continue };
        let Some(input) = definition.inputs.iter().find(|i| i.input_id == endstop.input) else { continue };
        if !ctx.on_board(input.pin.board.as_ref()) {
            continue;
        }
        let Some(configured) = config.endstops.instance(instance).filter(|e| e.enable.value) else {
            continue;
        };
        let Some(pin) = &configured.pin else { continue };
        if pin_identity(&pin.value) != pin_identity(&input.pin.pin) {
            ctx.error(
                "CFG_E020",
                Subject::Pin { id: input.pin.pin.clone() },
                "Endstop pin differs",
                format!(
                    "Endstop {} expects input {} on {}, but [endstops] {instance}.pin is {}; the bench's override would \
                     target a pin the firmware does not read",
                    endstop.endstop_id,
                    input.input_id.as_str(),
                    input.pin.pin,
                    pin.value
                ),
            );
            ctx.at(CONFIG_INI, Some("endstops"), Some(&format!("{instance}.pin")), pin.line);
        }
    }
    let Some(zprobe) = config.zprobe.as_ref().filter(|z| z.enable.value) else { return };
    let Some(probe_pin) = &zprobe.probe_pin else { return };
    let probe_inputs: Vec<_> = definition
        .probes
        .iter()
        .filter_map(|p| definition.inputs.iter().find(|i| i.input_id == p.input))
        .filter(|i| ctx.on_board(i.pin.board.as_ref()))
        .collect();
    if !probe_inputs.is_empty()
        && !probe_inputs.iter().any(|i| pin_identity(&i.pin.pin) == pin_identity(&probe_pin.value))
    {
        let input = probe_inputs[0];
        ctx.error(
            "CFG_E020",
            Subject::Pin { id: input.pin.pin.clone() },
            "Probe pin differs",
            format!(
                "The definition's probe input {} is on {}, but [zprobe] probe_pin is {}",
                input.input_id.as_str(),
                input.pin.pin,
                probe_pin.value
            ),
        );
        ctx.at(CONFIG_INI, Some("zprobe"), Some("probe_pin"), probe_pin.line);
    }
}

/// `CFG_I003`: where the definition's values came from.
fn imported_values(ctx: &mut Ctx<'_>) {
    let definition = ctx.definition;
    for note in definition.field_notes.iter().filter(|n| n.origin == FieldOrigin::Imported) {
        let message = format!("{} was taken from config.ini", note.path);
        ctx.push(
            "CFG_I003",
            FindingSeverity::Info,
            Subject::File { id: note.path.clone() },
            "Value from config.ini",
            message,
        );
    }
}

fn restart_pending(ctx: &mut Ctx<'_>, inputs: &BoardInputs<'_>) {
    let Some(booted) = inputs.booted_hashes else { return };
    let config = match inputs.config {
        ConfigInput::Present(document) => Some(document.source_hash),
        _ => None,
    };
    let simulation = inputs.simulation.map(|s| s.source_hash);
    for (file, booted, disk) in
        [(CONFIG_INI, booted.config, config), (SIMULATION_INI, booted.simulation, simulation)]
    {
        if booted != disk {
            ctx.warning(
                "CFG_W013",
                Subject::File { id: file.to_owned() },
                "Restart pending",
                format!("{file} on disk differs from the file the firmware booted with"),
            );
            ctx.at(file, None, None, None).restart();
        }
    }
}

fn foreign_sections(ctx: &mut Ctx<'_>, simulation: &SimulationDocument) {
    for (name, line) in simulation.foreign_sections() {
        ctx.error(
            "CFG_E018",
            Subject::File { id: format!("{SIMULATION_INI}[{name}]") },
            "Unsupported simulation.ini section",
            format!("simulation.ini contains [{name}]; only [thermal] is supported (spec 13.6)"),
        );
        ctx.at(SIMULATION_INI, Some(name), None, Some(*line)).regenerate();
    }
}

/// `CFG_W014` and `CFG_W040`.
fn thermal_text(ctx: &mut Ctx<'_>, simulation: Option<&SimulationDocument>) {
    let heaters = board_heaters(ctx.definition, ctx.board);
    for heater in &heaters {
        if !simulation.is_some_and(|s| s.thermal.contains_key(&heater.config_name)) {
            ctx.warning(
                "CFG_W014",
                Subject::Peripheral { id: heater.peripheral_id.clone() },
                "Heater not simulated",
                format!(
                    "Heater {} has no [thermal] binding in simulation.ini: the firmware reads a static ADC value",
                    heater.config_name
                ),
            );
            ctx.at(SIMULATION_INI, Some("thermal"), None, None).regenerate();
        }
    }
    let Some(simulation) = simulation else { return };
    let generated = generate_simulation_ini(ctx.definition, ctx.board);
    if generated.as_deref() != Some(simulation.text.as_str()) {
        ctx.warning(
            "CFG_W040",
            Subject::File { id: SIMULATION_INI.to_owned() },
            "simulation.ini edited by hand",
            "simulation.ini differs from the text generated from the definition".into(),
        );
        ctx.at(SIMULATION_INI, None, None, None).regenerate();
    }
}

/// `CFG_E013`, `CFG_E014`, `CFG_E017`, `CFG_E019`.
fn thermal_bindings(
    ctx: &mut Ctx<'_>,
    document: &ConfigDocument,
    config: &BoardConfig,
    simulation: &SimulationDocument,
) {
    if !simulation.has_thermal() {
        return;
    }
    if config.legacy_simulated_thermal {
        let line =
            document.sections.iter().find(|s| s.name == SIMULATED_THERMAL).map(|s| s.line_range.start + 1);
        ctx.error(
            "CFG_E017",
            Subject::ConfigKey { section: SIMULATED_THERMAL.into(), instance: None, key: String::new() },
            "Two thermal models",
            "config.ini contains [simulated thermal] while simulation.ini has [thermal]".into(),
        );
        ctx.at(CONFIG_INI, Some(SIMULATED_THERMAL), None, line).suggest(Suggestion::EditConfig {
            description: "Comment out the [simulated thermal] section".into(),
            base_hash: Some(base_hash(document)),
            edits: vec![ConfigEdit::RemoveSection { section: SIMULATED_THERMAL.into() }],
        });
    }
    let motion_pins = config.motion_output_pins();
    for (name, binding) in &simulation.thermal {
        let subject = || Subject::Thermal { id: name.clone() };
        let control = config.temperature_control(name);
        let missing: Vec<&str> = ["heater_pin", "thermistor_pin"]
            .into_iter()
            .filter(|key| control.is_none_or(|c| !c.raw.contains_key(*key)))
            .collect();
        if !missing.is_empty() {
            ctx.error(
                "CFG_E013",
                subject(),
                "Heater pins implicit",
                format!(
                    "[thermal] binds {name}, but [temperature control] {name} does not set {} explicitly",
                    missing.join(" and ")
                ),
            );
            ctx.at(CONFIG_INI, Some("temperature control"), Some(&format!("{name}.{}", missing[0])), None);
        }
        if let Some(control) = control.filter(|c| !c.uses_thermistor()) {
            let sensor = control.sensor.as_ref();
            ctx.error(
                "CFG_E014",
                subject(),
                "Non-thermistor sensor",
                format!(
                    "[thermal] binds {name}, but [temperature control] {name}.sensor is `{}`; only thermistors are \
                     simulated",
                    sensor.map_or("", |s| s.value.as_str())
                ),
            );
            ctx.at(
                CONFIG_INI,
                Some("temperature control"),
                Some(&format!("{name}.sensor")),
                sensor.and_then(|s| s.line),
            );
        }
        let pairs = [
            ("heater_pin", control.and_then(|c| c.heater_pin.as_ref())),
            ("sensor_channel", control.and_then(|c| c.thermistor_pin.as_ref())),
        ];
        for (key, configured) in pairs {
            let Some(bound) = binding.get(key) else { continue };
            let bound_id = pin_identity(&bound.value);
            let mismatch = configured.is_some_and(|c| pin_identity(&c.value) != bound_id);
            let motion = key == "heater_pin" && bound_id.as_ref().is_some_and(|id| motion_pins.contains(id));
            if mismatch || motion {
                let why = if motion {
                    format!("{} is a motion output", bound.value)
                } else {
                    format!("[temperature control] {name} uses another pin")
                };
                ctx.error(
                    "CFG_E019",
                    Subject::Thermal { id: format!("{name}.{key}") },
                    "Thermal binding pin",
                    format!("[thermal] {name}.{key} = {}: {why}", bound.value),
                );
                ctx.at(SIMULATION_INI, Some("thermal"), Some(&format!("{name}.{key}")), Some(bound.line))
                    .regenerate();
            }
        }
    }
}
