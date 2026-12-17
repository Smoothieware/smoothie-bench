//! Laser (`[laser]`, `Laser.cpp`): PWM power that follows the executing block's `S` value and speed, `M221`
//! power scale, PWM frequency and auto-power switch, and the `fire` test command.
//!
//! The firmware recomputes the power on a ticker (`proportional_power_frequency`, at most the PWM frequency)
//! from the block the step ticker is executing. Fast mode reports motion as whole pieces, so the duty changes
//! once per piece (at the piece start, from the piece's mean speed ratio: speed is linear within a piece) and
//! once when the last block finishes. Differences:
//! - A duty step per piece (at most 20 ms long) instead of a ramp at the ticker rate.
//! - `fire <power> <ms>` keeps the console busy for the duration (the engine has no laser tick), then turns the
//!   laser off at the right simulated time; the firmware answers at once and counts the duration down.
//! - The TTL pin is allocated but never driven, like the firmware (`ttl_used` is never set true).
use super::Handled;
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::motion::MotionOutput;
use crate::pins::{pwm_channel, PinSpec};
use crate::robot::TagInfo;
use std::fmt::Write as _;

#[cfg(test)]
mod tests;

/// Laser state.
#[allow(clippy::struct_excessive_bools)] // Independent firmware flags (Laser.cpp members).
#[derive(Debug, Clone)]
pub struct Laser {
    /// Bench PWM channel of `pwm_pin`.
    channel: u8,
    /// `inverted_pwm`.
    inverting: bool,
    /// `ttl_pin` (allocated, never driven).
    ttl: Option<PinSpec>,
    /// `maximum_power`.
    max_power: f32,
    /// `minimum_power`.
    min_power: f32,
    /// `maximum_s_value`.
    max_s: f32,
    /// `default_power` (the firmware stores it in the Robot's `s_value` at boot).
    default_power: f32,
    /// M221 S / 100.
    scale: f32,
    /// `!proportional_power`, M221 P.
    disable_auto_power: bool,
    /// Ticker period, µs (`1000000 / min(proportional_power_frequency, pwm frequency)`).
    us_per_tick: i64,
    /// `fire` manual mode.
    manual_fire: bool,
    /// End of a timed `fire`, simulated µs.
    fire_until: Option<u64>,
    /// `laser_on`.
    on: bool,
    /// The duty last written to the PWM channel (`Pwm::get`).
    duty: f32,
}

impl Laser {
    /// From `[laser]`; `None` when disabled or the PWM pin is not valid (messages in `log`).
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        log.push("DEBUG: configure laser\n".into());
        let laser = Self::build(cfg, io, log);
        if laser.is_none() {
            log.push("INFO: No laser configured\n".into());
        }
        laser
    }

    fn build(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        if !cfg.has_section("laser") {
            return None;
        }
        let m = cfg.section("laser");
        if !cfg::boolean(&m, "enable", false) {
            return None;
        }
        let pin = cfg::string(&m, "pwm_pin", "nc");
        let channel = pwm_channel(&pin)
            .filter(|c| pin.trim().len() == 6 && !io.pwm.allocated[usize::from(*c)] && io.pwm.allocate(*c));
        let Some(channel) = channel else {
            log.push("ERROR: laser-config: Specified pin is not a valid PWM pin.\n".into());
            return None;
        };
        let inverting = cfg::boolean(&m, "inverted_pwm", false);
        let ttl = PinSpec::parse(&cfg::string(&m, "ttl_pin", "nc"));
        if let Some(spec) = ttl {
            io.pins.add_output(spec.index, spec.inverted);
        }
        let pwm_frequency = io.pwm.frequency_of(channel);
        let pp_frequency =
            u32::try_from(cfg::int(&m, "proportional_power_frequency", 10_000)).unwrap_or(u32::MAX);
        let frequency = pp_frequency.min(pwm_frequency);
        log.push(format!("INFO: configure-laser: setting proportional power frequency to {frequency}Hz\n"));
        let mut laser = Self {
            channel,
            inverting,
            ttl,
            max_power: cfg::float(&m, "maximum_power", 1.0),
            min_power: cfg::float(&m, "minimum_power", 0.0),
            max_s: cfg::float(&m, "maximum_s_value", 1.0),
            default_power: cfg::float(&m, "default_power", 0.8),
            scale: 1.0,
            disable_auto_power: !cfg::boolean(&m, "proportional_power", true),
            us_per_tick: i64::from(1_000_000 / frequency.max(1)),
            manual_fire: false,
            fire_until: None,
            on: false,
            duty: 0.0,
        };
        laser.write_duty(io, if inverting { 1.0 } else { 0.0 });
        laser.set_power(io, 0.0);
        Some(laser)
    }

    /// Current power in percent (`get_current_power`: the PWM duty, un-inverted, times 100), as `?` prints it
    /// in `|L:`.
    pub fn current_power(&self) -> f32 {
        let p = self.duty;
        (if self.inverting { 1.0 - p } else { p }) * 100.0
    }

    /// `default_power`, which the firmware writes into the Robot's `s_value` when the laser is configured.
    pub fn default_power(&self) -> f32 {
        self.default_power
    }

    /// The TTL pin, if configured (allocated as an output, never driven).
    pub fn ttl_pin(&self) -> Option<PinSpec> {
        self.ttl
    }

    fn write_duty(&mut self, io: &mut Io, duty: f32) {
        self.duty = duty.clamp(0.0, 1.0);
        io.set_duty(self.channel, self.duty);
    }

    /// `set_laser_power`: returns `on`.
    fn set_power(&mut self, io: &mut Io, power: f32) -> bool {
        let power = power.clamp(0.0, 1.0);
        if power > 0.00001 {
            self.write_duty(io, if self.inverting { 1.0 - power } else { power });
            self.on = true;
        } else {
            self.write_duty(io, if self.inverting { 1.0 } else { 0.0 });
            self.on = false;
        }
        self.on
    }

    /// `get_laser_power` for a G1-G3 block with `s_value` at speed ratio `ratio`, then the min/max mapping of
    /// `set_proportional_power`. `S` is stored as 1.11 fixed point in 12 bits (values of 2 or more wrap).
    fn block_power(&self, s_value: f32, ratio: f32) -> f32 {
        let fixed = ((s_value * 2048.0).round() as i64 & 0xFFF) as f32;
        let requested = fixed / 2048.0 / self.max_s;
        let ratio = if self.disable_auto_power { 1.0 } else { ratio };
        let power = requested * ratio * self.scale;
        (self.max_power - self.min_power) * power + self.min_power
    }

    /// Ends a timed `fire` whose time has come.
    fn expire(&mut self, io: &mut Io) {
        if self.manual_fire && self.fire_until.is_some_and(|t| t <= io.now_us) {
            self.set_power(io, 0.0);
            self.manual_fire = false;
            self.fire_until = None;
        }
    }

    /// The motion side of `set_proportional_power` (see the module notes).
    fn motion(
        &mut self,
        io: &mut Io,
        output: &MotionOutput,
        info: Option<TagInfo>,
        hold: bool,
        queue_empty: bool,
    ) {
        self.expire(io);
        if self.manual_fire {
            return;
        }
        match output {
            MotionOutput::Piece { speed_ratio, .. } => {
                if hold {
                    self.set_power(io, 0.0);
                    return;
                }
                match info {
                    Some(info) if !info.seek => {
                        let ratio = f32::midpoint(speed_ratio.0, speed_ratio.1);
                        let power = self.block_power(info.s_value, ratio);
                        self.set_power(io, power);
                    }
                    _ if self.on => {
                        self.set_power(io, 0.0);
                    }
                    _ => {}
                }
            }
            MotionOutput::BlockFinished { .. } if queue_empty && self.on => {
                self.set_power(io, 0.0);
            }
            _ => {}
        }
    }

    /// `M221`; returns the text to print.
    fn m221(&mut self, io: &mut Io, gc: &Gcode) -> String {
        if gc.args.is_empty() {
            return format!(
                "Laser power: {:6.2} %, disable auto power: {}, PWM frequency: {} Hz\n",
                self.scale * 100.0,
                u8::from(self.disable_auto_power),
                io.pwm.frequency_of(self.channel)
            );
        }
        if let Some(s) = gc.arg('S') {
            self.scale = s / 100.0;
        }
        if let Some(p) = gc.arg('P') {
            self.disable_auto_power = p as i32 > 0;
        }
        if let Some(r) = gc.arg('R') {
            io.set_frequency(self.channel, r as i32 as u32);
        }
        String::new()
    }

    /// The `fire` command after the help and halt checks: text, and the duration to wait (µs) for a timed fire.
    fn fire(&mut self, io: &mut Io, args: &str) -> (String, Option<u64>) {
        let mut words = args.split_whitespace();
        let power = words.next().unwrap_or("");
        let usage = "Usage: fire power% [durationms]|off|status\n";
        if power.is_empty() {
            return (usage.into(), None);
        }
        self.fire_until = None;
        if power == "status" {
            return (format!("laser manual state: {}\n", if self.manual_fire { "on" } else { "off" }), None);
        }
        let mut text = String::new();
        let mut duration = 0i64;
        let p = if power == "off" || power == "0" {
            text.push_str("turning laser off and returning to auto mode\n");
            0.0
        } else {
            let p = cfg::strtof(power);
            if p <= 0.0 {
                return (usage.into(), None);
            }
            let p = p.min(100.0);
            if let Some(d) = words.next() {
                duration = atoi(d) * 1000;
                if duration < self.us_per_tick {
                    return (
                        format!("WARNING: Minimal duration is {} us, not firing\n", self.us_per_tick),
                        None,
                    );
                }
                duration = duration / self.us_per_tick * self.us_per_tick;
                let _ = writeln!(
                    text,
                    "WARNING: Firing laser at {p:.2}% power, for {} ms, use fire off to stop test fire earlier",
                    duration / 1000
                );
            } else {
                let _ = writeln!(
                    text,
                    "WARNING: Firing laser at {p:.2}% power, entering manual mode use fire off to return to auto mode"
                );
            }
            p
        };
        self.manual_fire = self.set_power(io, p / 100.0);
        let wait = (self.manual_fire && duration > 0).then(|| {
            let us = duration.unsigned_abs();
            self.fire_until = Some(io.now_us + us);
            us
        });
        (text, wait)
    }

    /// `on_halt(true)`.
    fn halt(&mut self, io: &mut Io) {
        self.set_power(io, 0.0);
        self.manual_fire = false;
        self.fire_until = None;
    }
}

/// C `atoi`: optional sign and leading decimal digits, 0 when none.
fn atoi(text: &str) -> i64 {
    let text = text.trim_start();
    let (negative, rest) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let value = rest[..end].parse::<i64>().unwrap_or(0);
    if negative {
        -value
    } else {
        value
    }
}

/// `M221` (Laser part; the extruder module answers it too).
#[allow(clippy::unused_async)] // Same signature as the other module handlers, which wait.
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    if gc.code != 221 || gc.letter != crate::gcode::CommandLetter::M {
        return Ok(false);
    }
    Ok(ctx.with(|b| {
        let Board { modules, io, .. } = &mut *b;
        let Some(laser) = modules.laser.as_mut() else { return false };
        reply.print(laser.m221(io, gc));
        true
    }))
}

/// `fire` command; `None` for other commands or without a laser.
pub async fn handle_command(ctx: &Ctx, name: &str, args: &str, reply: &mut Reply) -> Option<bool> {
    if name != "fire" || ctx.with(|b| b.modules.laser.is_none()) {
        return None;
    }
    if args == "-h" {
        reply.print("fire laser: 0-100 | off\n");
        return Some(true);
    }
    if ctx.with(|b| b.halted) {
        reply.print("ignored while in ALARM state\n");
        return Some(true);
    }
    let (text, wait) = ctx.with(|b| {
        let Board { modules, io, .. } = &mut *b;
        modules.laser.as_mut().map_or((String::new(), None), |laser| laser.fire(io, args))
    });
    reply.print(text);
    if let Some(us) = wait {
        ctx.sleep_us(us, true).await;
        ctx.with(|b| {
            let Board { modules, io, .. } = &mut *b;
            if let Some(laser) = modules.laser.as_mut() {
                laser.expire(io);
            }
        });
    }
    Some(true)
}

/// `on_halt(true)`: laser off, manual mode ends.
pub fn on_halt(b: &mut Board) {
    let Board { modules, io, .. } = &mut *b;
    if let Some(laser) = modules.laser.as_mut() {
        laser.halt(io);
    }
}

/// Motion output: the power follows the executing block (off for G0, after halt, during feed hold, and when the
/// last queued block finishes).
pub fn on_motion(b: &mut Board, output: &MotionOutput) {
    let Board { modules, io, robot, motion, .. } = &mut *b;
    let Some(laser) = modules.laser.as_mut() else { return };
    let info = match output {
        MotionOutput::Piece { tag, .. } => robot.tag_info(*tag),
        _ => None,
    };
    laser.motion(io, output, info, motion.feed_hold(), motion.queued_blocks() == 0);
}
