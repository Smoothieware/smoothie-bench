//! Generators (spec 08 8.6, 8.12): a complete minimal `config.ini` and the `[thermal]`-only `simulation.ini` for
//! one board of a machine, deterministic for a given definition.
//!
//! Board membership: an element whose `board` is `Some(b)` belongs to `b`; `None` means "the machine's only
//! board", so it belongs to whichever board is generated.
use super::arm::{expected_arm, num};
use super::typed::ACTUATOR_NAMES;
use crate::definition::{
    ActuatorRole, AxisDefinition, AxisKind, HeaterDefinition, HeaterFault, HomeDirection, InputDefinition,
    LaserPowerSource, MachineDefinition, PeripheralDefinition, PinRef, ProcessKind, RelayPurpose,
    SensorFault, SpindleSpeedSource,
};
use crate::pin_syntax::{PinSignal, SmoothiePin};
use bench_types::BoardId;
use std::fmt::Write as _;

/// Step and direction pins the generator gives each actuator index: the Prime board's stepper pins for X, Y, Z
/// and E (`pins.md`, "Prime Board builtins") and two free pairs of gadgeteer header GA for epsilon and zeta.
pub const ACTUATOR_PINS: [(&str, &str); 6] =
    [("PD3", "PD4"), ("PK2", "PG2"), ("PG3", "PG4"), ("PC6", "PG5"), ("PJ6", "PJ9"), ("PJ10", "PJ11")];

/// Extra homing search distance beyond the axis travel, mm.
pub(crate) const HOMING_MARGIN_MM: f64 = 5.0;

/// Why a board's `config.ini` cannot be generated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GenerateError {
    /// The kinematics has no SmoothieV2 arm solution (`CFG_E016`).
    #[error("the kinematics has no SmoothieV2 arm solution")]
    NoArmSolution,
    /// A bound actuator has no `steps_per_unit`.
    #[error("actuator {0} has no steps_per_unit; set it in the definition to generate config.ini")]
    MissingSteps(u8),
    /// The bound actuators are not a contiguous run from index 0 (the firmware stops at the first gap).
    #[error(
        "actuator {0} is not bound while a higher actuator is; the firmware would ignore the higher ones"
    )]
    ActuatorGap(u8),
    /// An actuator index above 5.
    #[error("actuator {0} does not exist on SmoothieV2 (0 to 5)")]
    ActuatorOutOfRange(u8),
    /// An extruder on actuator 0 to 2 (the firmware drives extruder `t` with actuator `3 + t`).
    #[error("extruder {0} is on actuator {1}; SmoothieV2 drives extruder tool t with actuator 3 + t")]
    ExtruderActuator(String, u8),
    /// An endstop or probe names an input the definition does not have.
    #[error("{0} names input {1}, which the definition does not have")]
    MissingInput(String, String),
    /// Something the generator cannot express (the message says what).
    #[error("{0}")]
    Unsupported(String),
}

fn on_board(element: Option<&BoardId>, board: &BoardId) -> bool {
    element.is_none_or(|b| b == board)
}

fn pin_on_board(pin: &PinRef, board: &BoardId) -> bool {
    on_board(pin.board.as_ref(), board)
}

/// Instance names may hold letters, digits and `_` only (a `.` would split the key).
pub(crate) fn instance_name(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

/// The `config.ini` pin text of an input: its pin with `!` added when the input is active low.
fn input_pin_text(input: &InputDefinition) -> String {
    switch_pin_text(&input.pin.pin, input.active_level)
}

fn switch_pin_text(pin: &str, active_level: bool) -> String {
    if active_level || pin.contains('!') {
        pin.to_owned()
    } else {
        format!("{pin}!")
    }
}

/// `hwpwm` for a hardware PWM name, else `sigmadeltapwm`.
fn pwm_output_type(pin: &str) -> &'static str {
    match SmoothiePin::parse(pin) {
        Ok(SmoothiePin { signal: PinSignal::Pwm { .. }, .. }) => "hwpwm",
        _ => "sigmadeltapwm",
    }
}

/// A `config.ini` under construction: sections in insertion order.
#[derive(Default)]
struct Builder {
    sections: Vec<(String, Vec<(String, String)>)>,
}

impl Builder {
    fn set(&mut self, section: &str, key: impl Into<String>, value: impl Into<String>) {
        let entry = (key.into(), value.into());
        match self.sections.iter_mut().find(|(name, _)| name == section) {
            Some((_, entries)) => entries.push(entry),
            None => self.sections.push((section.to_owned(), vec![entry])),
        }
    }

    fn instance(&mut self, section: &str, instance: &str, pairs: &[(&str, String)]) {
        for (key, value) in pairs {
            self.set(section, format!("{instance}.{key}"), value.clone());
        }
    }

    fn finish(self) -> String {
        let mut out = String::new();
        for (index, (name, entries)) in self.sections.iter().enumerate() {
            if index > 0 {
                out.push('\n');
            }
            let _ = writeln!(out, "[{name}]");
            for (key, value) in entries {
                let _ = writeln!(out, "{key} = {value}");
            }
        }
        out
    }
}

fn s(text: &str) -> String {
    text.to_owned()
}

fn axis_of(definition: &MachineDefinition, letter: char) -> Option<&AxisDefinition> {
    definition.axes.iter().find(|axis| axis.axis_id.0 == letter)
}

fn input_of<'a>(
    definition: &'a MachineDefinition,
    owner: &str,
    id: &str,
) -> Result<&'a InputDefinition, GenerateError> {
    definition
        .inputs
        .iter()
        .find(|input| input.input_id.as_str() == id)
        .ok_or_else(|| GenerateError::MissingInput(owner.to_owned(), id.to_owned()))
}

fn write_actuators(
    definition: &MachineDefinition,
    board: &BoardId,
    out: &mut Builder,
) -> Result<(), GenerateError> {
    let mut bound: Vec<_> =
        definition.actuators.iter().filter(|a| on_board(a.board.as_ref(), board)).collect();
    bound.sort_by_key(|a| a.actuator.0);
    let linear_speed = definition
        .axes
        .iter()
        .filter(|axis| axis.kind == AxisKind::Linear)
        .map(|axis| axis.max_speed)
        .fold(0.0_f64, f64::max);
    for (expected, binding) in bound.iter().enumerate() {
        let index = binding.actuator.0;
        let name = *ACTUATOR_NAMES.get(usize::from(index)).ok_or(GenerateError::ActuatorOutOfRange(index))?;
        if usize::from(index) != expected {
            return Err(GenerateError::ActuatorGap(expected as u8));
        }
        let steps = binding.steps_per_unit.ok_or(GenerateError::MissingSteps(index))?;
        let (step_pin, dir_pin) = ACTUATOR_PINS[usize::from(index)];
        let mut pairs = vec![("steps_per_mm", num(steps))];
        let axis = match &binding.role {
            ActuatorRole::Motion { axis } => axis_of(definition, axis.0),
            _ => None,
        };
        match (&binding.role, axis) {
            (_, Some(axis)) => {
                pairs.push(("max_rate", num(axis.max_speed * 60.0)));
                pairs.push(("acceleration", num(axis.max_acceleration)));
            }
            (ActuatorRole::Coupled { .. }, None) if linear_speed > 0.0 => {
                pairs.push(("max_rate", num(linear_speed * 60.0)));
            }
            _ => {}
        }
        pairs.extend([("driver", s("external")), ("step_pin", s(step_pin)), ("dir_pin", s(dir_pin))]);
        out.instance("actuator", name, &pairs);
    }
    Ok(())
}

fn homing_flag(arm_solution: &str) -> Option<&'static str> {
    match arm_solution {
        "corexy" => Some("corexy_homing"),
        "linear_delta" => Some("delta_homing"),
        "rotary_delta" => Some("rdelta_homing"),
        "morgan" => Some("scara_homing"),
        _ => None,
    }
}

fn write_endstops(
    definition: &MachineDefinition,
    board: &BoardId,
    arm_solution: &str,
    out: &mut Builder,
) -> Result<(), GenerateError> {
    let mut first = true;
    for endstop in &definition.endstops {
        let input = input_of(definition, &format!("endstop {}", endstop.endstop_id), endstop.input.as_str())?;
        if !pin_on_board(&input.pin, board) {
            continue;
        }
        if first {
            if let Some(flag) = homing_flag(arm_solution) {
                out.instance("endstops", "common", &[(flag, s("true"))]);
            }
            first = false;
        }
        let name = instance_name(endstop.config_instance.as_deref().unwrap_or(&endstop.endstop_id));
        let mut pairs = vec![
            ("enable", s("true")),
            ("pin", input_pin_text(input)),
            ("axis", endstop.axis.0.to_ascii_uppercase().to_string()),
        ];
        let homing_axis =
            axis_of(definition, endstop.axis.0).filter(|axis| endstop.is_homing_end(definition, axis));
        if let Some(axis) = homing_axis {
            let direction =
                if axis.home_direction == HomeDirection::Min { "home_to_min" } else { "home_to_max" };
            let position = if endstop.is_rotary_delta_actuator(definition) {
                // Search slowly and keep the retract inside the checked rotary overrun.
                pairs.extend([("fast_rate", num(20.0)), ("slow_rate", num(4.0)), ("retract", num(2.0))]);
                endstop.trigger_position
            } else {
                axis.home_position
            };
            pairs.push(("homing_direction", s(direction)));
            pairs.push(("homing_position", num(position)));
            if let Some(travel) = endstop.homing_travel(definition) {
                // Homing from the far end must be able to reach past the switch, not stop exactly on it.
                let margin = if endstop.is_rotary_delta_actuator(definition) { 0.0 } else { HOMING_MARGIN_MM };
                pairs.push(("max_travel", num(travel + margin)));
            }
        } else {
            pairs.push(("homing_direction", s("none")));
            pairs.push(("limit_enable", s("true")));
        }
        out.instance("endstops", &name, &pairs);
    }
    Ok(())
}

fn write_probe(
    definition: &MachineDefinition,
    board: &BoardId,
    out: &mut Builder,
) -> Result<(), GenerateError> {
    let mut probes: Vec<&InputDefinition> = Vec::new();
    for probe in &definition.probes {
        let input = input_of(definition, &format!("probe {}", probe.probe_id), probe.input.as_str())?;
        // A touch probe and a tool setter may share the one probe input of a board.
        if pin_on_board(&input.pin, board)
            && !probes.iter().any(|seen| input_pin_text(seen) == input_pin_text(input))
        {
            probes.push(input);
        }
    }
    match probes.as_slice() {
        [] => Ok(()),
        [input] => {
            out.set("zprobe", "enable", "true");
            out.set("zprobe", "probe_pin", input_pin_text(input));
            Ok(())
        }
        _ => Err(GenerateError::Unsupported(format!(
            "board {} has {} probes; SmoothieV2 has one [zprobe]",
            board.as_str(),
            probes.len()
        ))),
    }
}

fn pwm_timer(pin: &str) -> Option<u8> {
    match SmoothiePin::parse(pin) {
        Ok(SmoothiePin { signal: PinSignal::Pwm { timer, .. }, .. }) => Some(timer),
        _ => None,
    }
}

/// PWM frequency of a hobby servo output.
const SERVO_PWM_FREQUENCY_HZ: f64 = 50.0;
/// Frequency the firmware gives a PWM timer whose section has no `frequency` (SmoothieV2 `main.cpp`, 10 kHz).
pub const DEFAULT_PWM_FREQUENCY_HZ: f64 = 10_000.0;

/// Records that `pin` uses a hardware PWM timer. SmoothieV2 sets a timer up only when its `[pwm1]`/`[pwm2]` section
/// exists; without it every `PWMn_m` pin of that timer is refused ("Selected HWPWM output pin is not valid",
/// observed with the real firmware), so each used timer gets a section with the stated or default frequency.
fn note_timer(timers: &mut Vec<(u8, bool, f64)>, pin: &str, hz: Option<f64>) {
    if let Some(timer) = pwm_timer(pin) {
        timers.push((timer, hz.is_some(), hz.unwrap_or(DEFAULT_PWM_FREQUENCY_HZ)));
    }
}

fn switch(out: &mut Builder, name: &str, pin: &str, kind: &str, commands: Option<(&str, &str)>) {
    let mut pairs = vec![("enable", s("true"))];
    if let Some((on, off)) = commands {
        pairs.push(("input_on_command", s(on)));
        pairs.push(("input_off_command", s(off)));
    }
    pairs.push(("output_pin", s(pin)));
    pairs.push(("output_type", s(kind)));
    out.instance("switch", &instance_name(name), &pairs);
}

#[allow(clippy::too_many_lines)]
fn write_peripherals(
    definition: &MachineDefinition,
    board: &BoardId,
    out: &mut Builder,
) -> Result<(), GenerateError> {
    let mut pwm_frequencies: Vec<(u8, bool, f64)> = Vec::new();
    let mut numbered_relays = 0_u32;
    for peripheral in &definition.peripherals {
        match peripheral {
            PeripheralDefinition::Spindle(spindle) => {
                if spindle.tool_mount == "turning" {
                    // The firmware defaults to a 300 mm/min Cartesian Z cap
                    // independent of gamma.max_rate. Clipping a G33 feed changes pitch.
                    if let Some(z) = definition.axes.iter().find(|a| a.axis_id.0.eq_ignore_ascii_case(&'z')) {
                        out.set("motion control", "z_axis_max_speed", num(z.max_speed * 60.0));
                    }
                    out.set("lathe", "enable", "true");
                    out.set("lathe", "use_qe", "true");
                    out.set("lathe", "encoder_ppr", "1000");
                    out.set("lathe", "index_pin", "PI5");
                    out.set("lathe", "index_edge", "rising");
                }
                let id = &spindle.peripheral_id;
                if let Some(pin) = spindle.enable_pin.as_ref().filter(|p| pin_on_board(p, board)) {
                    switch(out, id, &pin.pin, "digital", Some(("M3", "M5")));
                }
                if let SpindleSpeedSource::Pwm { pin, .. } = &spindle.speed_source {
                    if pin_on_board(pin, board) {
                        note_timer(&mut pwm_frequencies, &pin.pin, None);
                        switch(
                            out,
                            &format!("{id}_pwm"),
                            &pin.pin,
                            pwm_output_type(&pin.pin),
                            Some(("M3", "M5")),
                        );
                    }
                }
                if let Some(pin) = spindle.direction_pin.as_ref().filter(|p| pin_on_board(p, board)) {
                    switch(out, &format!("{id}_dir"), &pin.pin, "digital", Some(("M4", "M5")));
                }
            }
            PeripheralDefinition::Laser(laser) => {
                let LaserPowerSource::Pwm { pin, frequency_hz_hint } = &laser.power_source else {
                    return Err(GenerateError::Unsupported(format!(
                        "laser {} takes its power from a named value; SmoothieV2 [laser] needs a PWM pin",
                        laser.peripheral_id
                    )));
                };
                if !pin_on_board(pin, board) {
                    continue;
                }
                out.set("laser", "enable", "true");
                out.set("laser", "pwm_pin", pin.pin.clone());
                if let Some(ttl) = laser.enable_pin.as_ref().filter(|p| pin_on_board(p, board)) {
                    out.set("laser", "ttl_pin", ttl.pin.clone());
                }
                out.set("laser", "maximum_power", "1");
                out.set("laser", "minimum_power", "0");
                out.set("laser", "maximum_s_value", "1");
                note_timer(&mut pwm_frequencies, &pin.pin, *frequency_hz_hint);
            }
            PeripheralDefinition::Fan(fan) if pin_on_board(&fan.pwm_pin, board) => {
                let pin = &fan.pwm_pin.pin;
                note_timer(&mut pwm_frequencies, pin, None);
                switch(out, &fan.peripheral_id, pin, pwm_output_type(pin), Some(("M106", "M107")));
            }
            PeripheralDefinition::Relay(relay) if pin_on_board(&relay.output_pin, board) => {
                // The firmware refuses an output switch without a command. Loads with no usual G-code get
                // their own subcode of M42/M43; subcode 0 belongs to the pen solenoid.
                let (on, off) = match relay.purpose {
                    RelayPurpose::Coolant => ("M8".to_owned(), "M9".to_owned()),
                    RelayPurpose::PenSolenoid => ("M42".to_owned(), "M43".to_owned()),
                    _ => {
                        numbered_relays += 1;
                        (format!("M42.{numbered_relays}"), format!("M43.{numbered_relays}"))
                    }
                };
                switch(out, &relay.peripheral_id, &relay.output_pin.pin, "digital", Some((&on, &off)));
            }
            PeripheralDefinition::Servo(servo) if pin_on_board(&servo.pwm_pin, board) => {
                // Hobby servos expect a 50 Hz frame.
                note_timer(&mut pwm_frequencies, &servo.pwm_pin.pin, Some(SERVO_PWM_FREQUENCY_HZ));
                switch(out, &servo.peripheral_id, &servo.pwm_pin.pin, "hwpwm", Some(("M280", "M281")));
            }
            PeripheralDefinition::Gripper(gripper) => {
                if let Some(pin) = gripper.vacuum_pin.as_ref().filter(|p| pin_on_board(p, board)) {
                    switch(out, &gripper.peripheral_id, &pin.pin, "digital", Some(("M10", "M11")));
                }
            }
            PeripheralDefinition::ToolChanger(changer) => {
                let id = &changer.peripheral_id;
                if let Some(pin) = changer.drawbar_pin.as_ref().filter(|p| pin_on_board(p, board)) {
                    switch(out, &format!("{id}_drawbar"), &pin.pin, "digital", Some(("M64", "M65")));
                }
                for (suffix, pin, active_level) in changer.feedback_pins(&definition.inputs) {
                    if !pin_on_board(pin, board) {
                        continue;
                    }
                    let name = instance_name(&format!("{id}_{suffix}"));
                    let input = switch_pin_text(&pin.pin, active_level);
                    out.instance("switch", &name, &[("enable", s("true")), ("input_pin", input)]);
                }
            }
            PeripheralDefinition::Extruder(extruder) => {
                let Some(binding) = definition.actuators.iter().find(|a| a.actuator == extruder.actuator)
                else {
                    continue;
                };
                if !on_board(binding.board.as_ref(), board) {
                    continue;
                }
                let index = extruder.actuator.0;
                let tool_id = index
                    .checked_sub(3)
                    .ok_or_else(|| GenerateError::ExtruderActuator(extruder.peripheral_id.clone(), index))?;
                let pairs = [
                    ("enable", s("true")),
                    ("tool_id", tool_id.to_string()),
                    ("filament_diameter", num(extruder.filament_diameter_mm)),
                ];
                out.instance("extruder", &instance_name(&extruder.peripheral_id), &pairs);
            }
            PeripheralDefinition::Heater(heater) if pin_on_board(&heater.heater_pin, board) => {
                write_heater(heater, out);
            }
            _ => {}
        }
    }
    // A stated frequency wins over the default for the same timer.
    pwm_frequencies.sort_by_key(|(timer, stated, _)| (*timer, !*stated));
    pwm_frequencies.dedup_by_key(|(timer, _, _)| *timer);
    for (timer, _, hz) in pwm_frequencies {
        out.set(&format!("pwm{timer}"), "frequency", num(hz));
    }
    Ok(())
}

fn write_heater(heater: &HeaterDefinition, out: &mut Builder) {
    let thermal = &heater.thermal;
    let mut pairs = vec![
        ("enable", s("true")),
        ("thermistor_pin", heater.sensor_channel.pin.clone()),
        ("heater_pin", heater.heater_pin.pin.clone()),
        ("designator", heater.designator.clone()),
    ];
    if let Some(tool) = heater.tool_id {
        pairs.push(("tool_id", tool.to_string()));
    }
    pairs.extend([
        ("max_temp", num(heater.max_temp_c)),
        ("beta", num(thermal.beta_kelvin)),
        ("r0", num(thermal.reference_ohms)),
        ("t0", num(thermal.reference_c)),
        ("r1", num(thermal.parallel_ohms)),
        ("r2", num(thermal.pullup_ohms)),
    ]);
    out.instance("temperature control", &heater.config_name, &pairs);
}

/// The settings file of a Makera board's card (the firmware's `config.txt`).
pub const MAKERA_CARD_CONFIG: &str = "# Settings file of the Makera firmware on this board's card (the firmware's config.txt). The defaults for
# the model are built into the firmware; lines here override them.
sd_ok true
";

/// The tool rack file a Makera card needs (`custom_tool_slots.txt`: `number x y z`), from its selection map.
/// `None` for other controllers or a machine without a rack.
#[must_use]
pub fn makera_tool_slots(definition: &MachineDefinition) -> Option<String> {
    definition.controller.makera_model()?;
    let lines: String = definition
        .peripherals
        .iter()
        .filter_map(|p| match p {
            PeripheralDefinition::ToolChanger(changer) => Some(changer),
            _ => None,
        })
        .flat_map(|changer| changer.slots.iter().enumerate().map(move |(i, slot)| (changer, i, slot)))
        .filter_map(|(changer, i, slot)| {
            let number = u8::try_from(changer.tool_number(i)?).ok()?;
            let [x, y, z] = slot.position_mm;
            Some(format!("{number} {x:.3} {y:.3} {z:.3}\n"))
        })
        .collect();
    (!lines.is_empty()).then_some(lines)
}

/// Generates a complete minimal `config.ini` for `board` (spec 08 8.12).
///
/// # Errors
/// [`GenerateError`] when the definition cannot be expressed in SmoothieV2 keys.
pub fn generate_config(definition: &MachineDefinition, board: &BoardId) -> Result<String, GenerateError> {
    // A Makera controller has its model's settings built into the firmware; the card only overrides them.
    if definition.controller.makera_model().is_some() {
        let mut card = MAKERA_CARD_CONFIG.to_owned();
        for peripheral in &definition.peripherals {
            if let PeripheralDefinition::Spindle(spindle) = peripheral {
                card.push_str(&format!("spindle.max_rpm {:.0}\n", spindle.max_rpm));
            }
        }
        return Ok(card);
    }
    let arm = expected_arm(&definition.kinematics).ok_or(GenerateError::NoArmSolution)?;
    let mut out = Builder::default();
    let milling = definition.processes.iter().any(|p| p.process == ProcessKind::Milling);
    // The embedded Smoothie Control profile uses M20 to list files and G28
    // to home. GRBL mode disables the former and makes the latter park.
    let panel =
        definition.tree.links.iter().flat_map(|link| &link.visual).any(|visual| {
            visual.material_name.as_deref().is_some_and(|tag| tag.starts_with("screen:control:"))
        });
    out.set("general", "grbl_mode", if milling && !panel { "true" } else { "false" });
    out.set("general", "config-override", "false");
    out.set("motion control", "arm_solution", arm.arm_solution);
    // The firmware splits lines into segments by itself only for the linear delta; without this the other
    // non-linear solutions interpolate in actuator space and straight lines bow.
    if matches!(arm.arm_solution, "rotary_delta" | "morgan") {
        out.set("motion control", "delta_segments_per_second", "100");
    }
    if let Some((section, keys)) = &arm.section {
        for (key, value) in keys {
            out.set(section, key.clone(), value.clone());
        }
    }
    write_actuators(definition, board, &mut out)?;
    write_endstops(definition, board, arm.arm_solution, &mut out)?;
    write_probe(definition, board, &mut out)?;
    write_peripherals(definition, board, &mut out)?;
    out.set("network", "enable", "true");
    out.set("network", "webserver_enable", "true");
    out.set("network", "ip_address", "auto");
    for input in &definition.inputs {
        if pin_on_board(&input.pin, board)
            && matches!(input.kind, crate::definition::InputKind::ServoAlarm { .. })
        {
            // KillButton reads logical low. Invert once, here, so electrical high trips it.
            out.set("kill button", "enable", "true");
            out.set("kill button", "pin", format!("{}!", input.pin.pin));
            out.set("kill button", "toggle_enable", "true");
            out.set("kill button", "unkill_enable", "false");
        }
    }
    Ok(out.finish())
}

/// The heaters of `definition` whose heater pin is on `board`, in definition order.
#[must_use]
pub fn board_heaters<'a>(definition: &'a MachineDefinition, board: &BoardId) -> Vec<&'a HeaterDefinition> {
    definition
        .peripherals
        .iter()
        .filter_map(|p| match p {
            PeripheralDefinition::Heater(h) if pin_on_board(&h.heater_pin, board) => Some(h),
            _ => None,
        })
        .collect()
}

fn heater_fault(fault: HeaterFault) -> &'static str {
    match fault {
        HeaterFault::Normal => "normal",
        HeaterFault::Disconnected => "disconnected",
        HeaterFault::StuckOn => "stuck_on",
    }
}

fn sensor_fault(fault: SensorFault) -> &'static str {
    match fault {
        SensorFault::Normal => "normal",
        SensorFault::Disconnected => "disconnected",
        SensorFault::Shorted => "shorted",
        SensorFault::Frozen => "frozen",
    }
}

/// Generates `simulation.ini` for `board` (spec 08 8.6): `[thermal]` only, keys in the fixed order, no comments.
/// `None` when the board has no heater, because the firmware rejects an empty `[thermal]` section and treats a
/// missing file as "no synthetic heaters".
#[must_use]
pub fn generate_simulation_ini(definition: &MachineDefinition, board: &BoardId) -> Option<String> {
    let heaters = board_heaters(definition, board);
    if heaters.is_empty() {
        return None;
    }
    let mut out = String::from("[thermal]\n");
    for heater in heaters {
        let t = &heater.thermal;
        let mut pairs = vec![
            ("heater_pin", heater.heater_pin.pin.clone()),
            ("sensor_channel", heater.sensor_channel.pin.clone()),
            ("active_level", t.active_level.to_string()),
            ("ambient_c", num(t.ambient_c)),
            ("time_constant_seconds", num(t.time_constant_seconds)),
            ("full_power_rise_c", num(t.full_power_rise_c)),
            ("initial_c", num(t.initial_c)),
            ("reference_ohms", num(t.reference_ohms)),
            ("reference_c", num(t.reference_c)),
            ("beta_kelvin", num(t.beta_kelvin)),
            ("parallel_ohms", num(t.parallel_ohms)),
            ("pullup_ohms", num(t.pullup_ohms)),
        ];
        if let Some(lag) = t.sensor_lag_seconds {
            pairs.push(("sensor_lag_seconds", num(lag)));
        }
        pairs.push(("heater_fault", s(heater_fault(t.heater_fault))));
        pairs.push(("sensor_fault", s(sensor_fault(t.sensor_fault))));
        for (key, value) in pairs {
            let _ = writeln!(out, "{}.{key} = {value}", heater.config_name);
        }
    }
    Some(out)
}
