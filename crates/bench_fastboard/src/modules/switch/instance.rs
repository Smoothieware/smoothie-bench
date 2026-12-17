//! One switch instance: configuration, output stages, `get_info` and the on/off actions (`Switch.cpp`).
use crate::cfg::{self, Keys};
use crate::engine::io::Io;
use crate::gcode::{CommandLetter, Gcode};
use crate::pins::{pwm_channel, PinSpec};
use std::fmt::Write as _;

/// Unsupported-feature name reported when a sigma-delta output is set to a partial value.
pub(super) const SIGMA_DELTA_PARTIAL: &str = "sigmadeltapwm switch duty between 0 and 255 (pin held on)";

/// `ROUND2DP`: value times 100, rounded to an integer.
pub(super) fn round2dp(value: f32) -> i32 {
    (value * 100.0).round() as i32
}

/// A switch's output stage.
#[derive(Debug, Clone)]
pub(super) enum Output {
    /// `digital`: a GPIO.
    Digital(PinSpec),
    /// `sigmadeltapwm`: a GPIO with the 2 kHz sigma-delta modulator.
    SigmaDelta(SigmaDelta),
    /// `hwpwm`: a hardware PWM channel (name kept for `get_info`).
    Hwpwm {
        /// Bench channel index.
        channel: u8,
        /// The configured name (`Pwm::to_string`).
        name: String,
    },
}

/// `SigmaDeltaPwm` state: `pwm < 0` means the pin is a plain level set with `set`.
#[derive(Debug, Clone)]
pub(super) struct SigmaDelta {
    pub(super) pin: PinSpec,
    pub(super) max: i32,
    pub(super) pwm: i32,
}

impl SigmaDelta {
    /// `pwm(n)`; returns `true` when the level is approximated (partial duty).
    pub(super) fn set_pwm(&mut self, io: &mut Io, value: i32) -> bool {
        self.pwm = value.clamp(0, self.max);
        match self.pwm {
            0 => {
                io.set_logical(&self.pin, false);
                false
            }
            255 => {
                io.set_logical(&self.pin, true);
                false
            }
            _ => {
                io.set_logical(&self.pin, true);
                true
            }
        }
    }

    /// `set(bool)`.
    pub(super) fn set(&mut self, io: &mut Io, value: bool) {
        self.pwm = -1;
        io.set_logical(&self.pin, value);
    }
}

/// An output switch.
#[derive(Debug, Clone)]
pub(super) struct OutputSwitch {
    pub(super) output: Output,
    /// `input_on_command` letter and code (`None` when not legal).
    pub(super) on: Option<(char, u16)>,
    /// `input_off_command` letter and code.
    pub(super) off: Option<(char, u16)>,
    /// `subcode` (8 bits), overridden by a `.n` in either command.
    pub(super) subcode: u16,
    /// `switch_value`.
    pub(super) value: f32,
    /// `default_on_value` (hwpwm).
    pub(super) default_on: f32,
    pub(super) halt_setting: bool,
    pub(super) ignore_on_halt: bool,
}

/// An input switch.
#[derive(Debug, Clone)]
pub(super) struct InputSwitch {
    pub(super) pin: PinSpec,
    pub(super) toggle: bool,
    pub(super) on_command: String,
    pub(super) off_command: String,
    pub(super) pin_state: bool,
}

/// Output or input switch.
#[derive(Debug, Clone)]
pub(super) enum Kind {
    Output(OutputSwitch),
    Input(InputSwitch),
}

/// One `[switch.<name>]` instance.
#[derive(Debug, Clone)]
pub(super) struct Switch {
    pub(super) name: String,
    pub(super) state: bool,
    pub(super) kind: Kind,
}

/// What one matching switch must do for a G-code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    On,
    Off,
}

/// `GCodeProcessor::parse_code` after the letter: `106` or `106.1` gives (code, subcode).
pub(super) fn parse_code(text: &str) -> (u16, u16) {
    let digits = |s: &str| -> (u16, usize) {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let value = s[..end].bytes().fold(0u16, |a, d| a.wrapping_mul(10).wrapping_add(u16::from(d - b'0')));
        (value, end)
    };
    let (code, end) = digits(text);
    let sub = text[end..].strip_prefix('.').map_or(0, |rest| digits(rest).0);
    (code, sub)
}

impl Switch {
    /// `Switch::configure`; `None` when the firmware refuses the switch (messages in `log`).
    pub(super) fn configure(name: &str, keys: &Keys, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        let input_pin = cfg::string(keys, "input_pin", "");
        if !input_pin.is_empty() {
            let Some(pin) = PinSpec::parse(&input_pin) else {
                log.push(format!("ERROR: switch-config - illegal pin: {input_pin}\n"));
                return None;
            };
            io.pins.add_input(&pin);
            let toggle = cfg::string(keys, "input_pin_behavior", "momentary") != "momentary";
            let pin_state = io.pins.get(&pin);
            return Some(Self {
                name: name.to_owned(),
                state: !toggle && pin_state,
                kind: Kind::Input(InputSwitch {
                    pin,
                    toggle,
                    on_command: cfg::string(keys, "output_on_command", "").replace('_', " "),
                    off_command: cfg::string(keys, "output_off_command", "").replace('_', " "),
                    pin_state,
                }),
            });
        }
        let mut subcode = u16::from(cfg::int(keys, "subcode", 0) as u8);
        let on_text = cfg::string(keys, "input_on_command", "");
        let off_text = cfg::string(keys, "input_off_command", "");
        if on_text.is_empty() && off_text.is_empty() {
            log.push("ERROR: switch-config - output pin has no command to trigger it\n".into());
            return None;
        }
        let state = cfg::boolean(keys, "startup_state", false);
        let halt_setting = cfg::boolean(keys, "halt_set_to", false);
        let ignore_on_halt = cfg::boolean(keys, "ignore_on_halt", false);
        let kind = cfg::string(keys, "output_type", "");
        let pin_text = cfg::string(keys, "output_pin", "nc");
        let mut value = 0.0;
        let mut default_on = 0.0;
        let output = match kind.as_str() {
            "sigmadeltapwm" => {
                let Some(pin) = PinSpec::parse(&pin_text) else {
                    log.push(format!("ERROR: SigmaDeltaPwm: ERROR invalid pin {pin_text}\n"));
                    log.push("ERROR: switch-config - Selected sigmadelta pin is invalid\n".into());
                    return None;
                };
                io.pins.add_output(pin.index, pin.inverted);
                let max = (cfg::int(keys, "max_pwm", 255).clamp(0, 255)) as i32;
                let mut sd = SigmaDelta { pin, max, pwm: -1 };
                value = cfg::int(keys, "startup_value", i64::from(max)) as f32;
                if state {
                    if sd.set_pwm(io, value as i32) {
                        log.push(format!(
                            "WARNING: {}: {SIGMA_DELTA_PARTIAL} is not emulated in fast mode\n",
                            crate::engine::UNSUPPORTED
                        ));
                    }
                } else {
                    sd.set(io, false);
                }
                Output::SigmaDelta(sd)
            }
            "digital" => {
                let Some(pin) = PinSpec::parse(&pin_text) else {
                    log.push("ERROR: switch-config - Selected digital pin is invalid\n".into());
                    return None;
                };
                io.pins.add_output(pin.index, state ^ pin.inverted);
                Output::Digital(pin)
            }
            "hwpwm" => {
                let channel = pwm_channel(&pin_text).filter(|c| {
                    pin_text.trim().len() == 6 && !io.pwm.allocated[usize::from(*c)] && io.pwm.allocate(*c)
                });
                let Some(channel) = channel else {
                    log.push("ERROR: switch-config - Selected HWPWM output pin is not valid\n".into());
                    return None;
                };
                value = cfg::float(keys, "startup_value", 0.0);
                default_on = cfg::float(keys, "default_on_value", 0.0);
                io.set_duty(channel, if state { default_on } else { value } / 100.0);
                Output::Hwpwm { channel, name: pin_text.trim().to_owned() }
            }
            _ => {
                log.push(format!("ERROR: switch-config - output pin type is not valid: {kind}\n"));
                return None;
            }
        };
        let mut command = |text: &str, which: &str| {
            let mut chars = text.chars();
            if let (Some(letter), true) = (chars.next(), text.chars().count() >= 2) {
                let (code, sub) = parse_code(chars.as_str());
                if sub != 0 {
                    subcode = sub;
                }
                Some((letter, code))
            } else {
                log.push(format!("WARNING: switch-config - {which} is not legal\n"));
                None
            }
        };
        let on = command(&on_text, "input_on_command");
        let off = command(&off_text, "input_off_command");
        Some(Self {
            name: name.to_owned(),
            state,
            kind: Kind::Output(OutputSwitch {
                output,
                on,
                off,
                subcode,
                value,
                default_on,
                halt_setting,
                ignore_on_halt,
            }),
        })
    }

    /// `get_info`.
    pub(super) fn info(&self, io: &Io) -> String {
        let mut s = String::new();
        match &self.kind {
            Kind::Input(input) => {
                let _ = write!(s, "INPUT:{},", input.pin.host_name());
                s.push_str(if input.toggle { "toggle," } else { "momentary," });
                if !input.on_command.is_empty() {
                    let _ = write!(s, "OUTPUT_ON_COMMAND:{},", input.on_command);
                }
                if !input.off_command.is_empty() {
                    let _ = write!(s, "OUTPUT_OFF_COMMAND:{},", input.off_command);
                }
            }
            Kind::Output(o) => {
                match &o.output {
                    Output::Digital(pin) => {
                        let _ = write!(s, "OUTPUT:{},digital,", pin.host_name());
                    }
                    Output::SigmaDelta(sd) => {
                        let _ = write!(s, "OUTPUT:{},sigmadeltapwm,", sd.pin.host_name());
                    }
                    Output::Hwpwm { channel, name } => {
                        let duty = io.pwm.duty[usize::from(*channel)] * 100.0;
                        let _ = write!(s, "OUTPUT:{name}:{},hwpwm,", crate::cfmt::f(duty));
                    }
                }
                if let Some((letter, code)) = o.on {
                    let _ = write!(s, "INPUT_ON_COMMAND:{letter}{code},");
                }
                if let Some((letter, code)) = o.off {
                    let _ = write!(s, "INPUT_OFF_COMMAND:{letter}{code},");
                }
                if o.subcode != 0 {
                    let _ = write!(s, "SUBCODE:{},", o.subcode);
                }
            }
        }
        s
    }

    /// `request("set-state")`: `(accepted, approximated)`.
    pub(super) fn set_state(&mut self, io: &mut Io, on: bool) -> (bool, bool) {
        let Kind::Output(o) = &mut self.kind else { return (false, false) };
        self.state = on;
        let mut approx = false;
        match &mut o.output {
            Output::SigmaDelta(sd) if on => approx = sd.set_pwm(io, o.value as i32),
            Output::SigmaDelta(sd) => sd.set(io, false),
            Output::Hwpwm { channel, .. } => {
                io.set_duty(*channel, if on { o.default_on } else { o.value } / 100.0);
            }
            Output::Digital(pin) => io.set_logical(pin, on),
        }
        (true, approx)
    }

    /// `request("set-value")`: `(accepted, approximated)`.
    pub(super) fn set_value(&mut self, io: &mut Io, value: f32) -> (bool, bool) {
        let Kind::Output(o) = &mut self.kind else { return (false, false) };
        o.value = value;
        let mut approx = false;
        match &mut o.output {
            Output::SigmaDelta(sd) => {
                approx = sd.set_pwm(io, value as i32);
                self.state = value > 0.0;
            }
            Output::Hwpwm { channel, .. } => {
                io.set_duty(*channel, value / 100.0);
                // Firmware quirk: `ROUND2DP(switch_value) != ROUND2DP(switch_value)` is always false.
                self.state = false;
            }
            Output::Digital(pin) => {
                self.state = value > 0.0001;
                io.set_logical(pin, self.state);
            }
        }
        (true, approx)
    }

    /// `on_halt(true)`.
    pub(super) fn halt(&mut self, io: &mut Io) {
        match &mut self.kind {
            Kind::Output(o) => {
                if o.ignore_on_halt {
                    return;
                }
                match &mut o.output {
                    Output::Digital(pin) => io.set_logical(pin, o.halt_setting),
                    Output::SigmaDelta(sd) => sd.set(io, o.halt_setting),
                    Output::Hwpwm { channel, .. } => io.set_duty(*channel, o.value / 100.0),
                }
                self.state = o.halt_setting;
            }
            // Input switches have no output; `halt_set_to` is never read for them (false).
            Kind::Input(_) => self.state = false,
        }
    }

    /// `handle_gcode` needs `wait_for_idle` before applying (sigma-delta with an unchanged `S` does not).
    pub(super) fn needs_wait(&self, gc: &Gcode, action: Action) -> bool {
        let Kind::Output(o) = &self.kind else { return false };
        match (&o.output, action, gc.arg('S')) {
            (Output::SigmaDelta(sd), Action::On, Some(s)) => sigma_value(sd, s) != sd.pwm,
            _ => true,
        }
    }

    /// Applies a matched on/off G-code (after the wait); returns `true` when a level is approximated.
    pub(super) fn apply(&mut self, io: &mut Io, gc: &Gcode, action: Action) -> bool {
        let Kind::Output(o) = &mut self.kind else { return false };
        let mut approx = false;
        match (action, &mut o.output) {
            (Action::On, Output::SigmaDelta(sd)) => {
                if let Some(s) = gc.arg('S') {
                    let v = sigma_value(sd, s);
                    if v != sd.pwm {
                        approx = sd.set_pwm(io, v);
                        self.state = v > 0;
                    }
                } else {
                    approx = sd.set_pwm(io, o.value as i32);
                    self.state = o.value > 0.0;
                }
            }
            (Action::On, Output::Hwpwm { channel, .. }) => {
                if gc.args.is_empty() {
                    io.set_duty(*channel, o.default_on / 100.0);
                    self.state = true;
                } else {
                    let mut v = 0.0;
                    if let Some(s) = gc.arg('S') {
                        v = s.clamp(0.0, 100.0);
                        io.set_duty(*channel, v / 100.0);
                    } else if let Some(p) = gc.arg('P') {
                        let frequency = io.pwm.frequency_of(*channel) as f32;
                        let duty = (p.max(0.0) * frequency / 1_000_000.0).clamp(0.0, 1.0);
                        io.set_duty(*channel, duty);
                        v = duty * 100.0;
                    }
                    self.state = round2dp(v) > round2dp(o.value);
                }
            }
            (Action::On, Output::Digital(pin)) => {
                io.set_logical(pin, true);
                self.state = true;
            }
            (Action::Off, output) => {
                self.state = false;
                match output {
                    Output::SigmaDelta(sd) => sd.set(io, false),
                    Output::Hwpwm { channel, .. } => io.set_duty(*channel, o.value / 100.0),
                    Output::Digital(pin) => io.set_logical(pin, false),
                }
            }
        }
        approx
    }
}

/// `roundf(S * max_pwm / 255)`.
pub(super) fn sigma_value(sd: &SigmaDelta, s: f32) -> i32 {
    (s * sd.max as f32 / 255.0).round() as i32
}

impl OutputSwitch {
    /// `match_input_on_gcode` / `match_input_off_gcode`.
    pub(super) fn matches(&self, command: Option<(char, u16)>, gc: &Gcode) -> bool {
        let Some((letter, code)) = command else { return false };
        let letter_ok = matches!((letter, gc.letter), ('M', CommandLetter::M) | ('G', CommandLetter::G));
        letter_ok && gc.code == code && gc.subcode == self.subcode
    }
}
