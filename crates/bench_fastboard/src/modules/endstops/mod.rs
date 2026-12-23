//! Endstops (`Endstops.cpp`): `[endstops]` configuration, the homing cycle (G28 / G28.2 / `$H`), the Smoothie
//! G28.3-G28.7 specials, M119, M206, M306, M500, M665, M666 and hard limits.
//!
//! Homing moves use the exact-mode bench handshake ([`bench`]): the bench owns the switch positions and forces
//! the input pins; the board arms a Homing record, waits for the acknowledgement, then polls the forced levels
//! on the firmware's 10 ms grid while the bench grants short lockstep windows.
use super::Handled;
use crate::cfg::Cfg;
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::{CommandLetter, Gcode};
use crate::motion::Motion;
use std::fmt::Write as _;

pub(in crate::modules) mod bench;
mod config;
mod homing;
mod slave;
#[cfg(test)]
pub(in crate::modules) mod tests;

use config::{Common, EndstopPin, HomingAxis};

/// `STATES` of the firmware module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Fast approach.
    Fast,
    /// Slow approach.
    Slow,
    /// Retract between the approaches.
    MovingBack,
    /// Idle (hard limits armed).
    NotHoming,
    /// Moving off the limit switches after homing.
    BackOffHome,
    /// `move_to_origin_after_home`.
    MoveToOrigin,
    /// A hard limit halted the board; limits disabled until every limit switch is released.
    LimitTriggered,
}

/// Endstops module state.
#[allow(clippy::struct_field_names, reason = "`endstops` is the firmware's name for the switch list")]
pub struct Endstops {
    endstops: Vec<EndstopPin>,
    homing: Vec<HomingAxis>,
    common: Common,
    limit_enabled: bool,
    next_limit_us: Option<u64>,
    status: Status,
    axis_to_home: homing::Axes,
}

impl Endstops {
    /// `None` when no endstop is enabled.
    pub fn configure(cfg: &Cfg, io: &mut Io, motion: &mut Motion, log: &mut Vec<String>) -> Option<Self> {
        log.push("DEBUG: configure endstops\n".to_owned());
        let Some(parsed) = config::load(cfg, io, motion.axis_count(), log) else {
            log.push("INFO: No endstops enabled\n".to_owned());
            return None;
        };
        motion.set_homed(false);
        Some(Self {
            endstops: parsed.endstops,
            homing: parsed.homing,
            common: parsed.common,
            limit_enabled: parsed.limit_enabled,
            next_limit_us: parsed.limit_enabled.then(|| bench::next_tick(io.now_us, LIMIT_PERIOD_US)),
            status: Status::NotHoming,
            axis_to_home: 0,
        })
    }

    /// All homing axes homed (`is_homed` request).
    pub fn is_homed(&self) -> bool {
        self.homing.iter().all(|h| h.pin_info.is_none() || h.homed)
    }

    /// Z has a homing endstop.
    pub fn can_z_home(&self) -> bool {
        self.homing.get(2).is_some_and(|h| h.pin_info.is_some())
    }

    /// Motors off: every axis unhomed (`clear_homed` request).
    pub fn clear_homed(&mut self) {
        for h in &mut self.homing {
            if h.pin_info.is_some() {
                h.homed = false;
            }
        }
    }

    /// Homing running (`get_homing_status` request).
    pub fn is_homing(&self) -> bool {
        !matches!(self.status, Status::NotHoming | Status::LimitTriggered)
    }
}

/// Runs `f` on the module with the rest of the board (the module is taken out meanwhile, so re-entrant hooks
/// such as `on_halt` see no endstops); `None` without the module.
fn with_es<R>(ctx: &Ctx, f: impl FnOnce(&mut Endstops, &mut Board) -> R) -> Option<R> {
    ctx.with(|b| on_board(b, f))
}

fn on_board<R>(b: &mut Board, f: impl FnOnce(&mut Endstops, &mut Board) -> R) -> Option<R> {
    let mut es = b.modules.endstops.take()?;
    let result = f(&mut es, b);
    b.modules.endstops = Some(es);
    Some(result)
}

/// G-code handler (G28 family, M119, M206, M306, M500, M665, M666).
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    // `clear_homed` (M18/M84) cannot reach the motion system; re-sync its homed flag here.
    if with_es(ctx, |es, b| b.motion.set_homed(es.is_homed())).is_none() {
        return Ok(false);
    }
    match (gc.letter, gc.code) {
        (CommandLetter::G, 28) => g28(ctx, gc, reply).await,
        (CommandLetter::M, 119 | 206 | 306 | 500 | 665 | 666) => {
            Ok(with_es(ctx, |es, b| mcode(es, b, gc, reply)).unwrap_or(false))
        }
        _ => Ok(false),
    }
}

fn axis_letter_index(c: char) -> usize {
    "XYZABC".find(c).unwrap_or(0)
}

async fn g28(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    let grbl = ctx.with(|b| b.grbl);
    match gc.subcode {
        0 if !grbl => homing::process_home_command(ctx, gc, reply).await,
        2 if grbl => homing::process_home_command(ctx, gc, reply).await,
        3 => {
            with_es(ctx, |es, b| {
                if gc.args.is_empty() {
                    for h in &mut es.homing {
                        h.homed = true;
                        b.motion.reset_axis_position(&[(h.axis_index, 0.0)]);
                    }
                } else {
                    for c in "XYZABC".chars() {
                        let i = axis_letter_index(c);
                        if let (Some(v), true) = (gc.arg(c), i < 3 || es.homing.len() > i) {
                            b.motion.reset_axis_position(&[(i, f64::from(v))]);
                            es.homing[i].homed = true;
                        }
                    }
                }
                b.motion.set_homed(es.is_homed());
            });
        }
        4 => {
            with_es(ctx, |es, b| {
                let mut values = Vec::new();
                for (i, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = gc.arg(c) {
                        values.push((i, f64::from(v)));
                        es.homing[i].homed = true;
                    }
                }
                b.motion.reset_actuator_position(&values);
                b.motion.set_homed(es.is_homed());
            });
        }
        5 => {
            with_es(ctx, |es, b| {
                for (i, h) in es.homing.iter_mut().enumerate() {
                    if gc.args.is_empty() || gc.has(char::from(b"XYZABC"[i])) {
                        h.homed = false;
                    }
                }
                b.motion.set_homed(es.is_homed());
            });
        }
        6 => {
            let text = with_es(ctx, |es, _| {
                es.homing.iter().fold(String::new(), |mut text, h| {
                    let _ = write!(text, "{}:{} ", h.axis, u8::from(h.homed));
                    text
                })
            });
            reply.print(text.unwrap_or_default());
            reply.append_nl = true;
        }
        7 => slave::home(ctx, gc, reply).await,
        _ => return Ok(false),
    }
    Ok(true)
}

fn mcode(es: &mut Endstops, b: &mut Board, gc: &Gcode, reply: &mut Reply) -> bool {
    match gc.code {
        119 => {
            reply.append_nl = true;
            let mut text = String::new();
            for h in &es.homing {
                let Some(p) = h.pin_info else { continue };
                let end = if h.home_direction { "_min" } else { "_max" };
                let _ = write!(text, "{}{end}:{} ", h.axis, u8::from(b.io.pins.get(&es.endstops[p].pin)));
            }
            text.push_str("pins- ");
            for e in &es.endstops {
                let home = if e.home { ":H" } else { "" };
                let limit = if e.limit_enable { ":L" } else { "" };
                let _ = write!(text, "({}{home}{limit}){} ", e.axis, e.pin.host_name());
            }
            reply.print(text);
        }
        206 => {
            let mut text = String::new();
            for h in es.homing.iter_mut().filter(|h| h.pin_info.is_some()) {
                if let Some(v) = gc.arg(h.axis) {
                    h.home_offset = v;
                }
            }
            for h in es.homing.iter().filter(|h| h.pin_info.is_some()) {
                let _ = write!(text, "{}: {:5.3} ", h.axis, f64::from(h.home_offset));
            }
            text.push_str(" will take effect next home\n");
            reply.print(text);
        }
        306 if es.common.rdelta => rotary_delta_m306(es, b, gc, reply),
        306 => set_homing_offset(es, b, gc, reply),
        500 => reply.print(m500_text(es)),
        665 => {
            if es.common.delta || es.common.scara {
                reply.append_nl = true;
                if let Some(z) = gc.arg('Z') {
                    es.homing[2].homing_position = z;
                }
                reply.print(format!(
                    "Max Z: {} ",
                    crate::cfmt::xfw(f64::from(es.homing[2].homing_position), 8, 3)
                ));
            }
        }
        666 => {
            for (i, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                if let Some(v) = gc.arg(c) {
                    es.common.trim[i] = v;
                }
            }
            let t = es.common.trim.map(f64::from);
            reply.print(format!("X: {:5.4} Y: {:5.4} Z: {:5.4}\n", t[0], t[1], t[2]));
        }
        _ => return false,
    }
    true
}

fn m500_text(es: &Endstops) -> String {
    let mut text = String::new();
    let offsets: [f64; 3] = std::array::from_fn(|i| f64::from(es.homing[i].home_offset));
    if es.common.rdelta {
        let _ = write!(
            text,
            ";Theta offset (degrees):\nM206 X{:.5} Y{:.5} Z{:.5}\n",
            offsets[0], offsets[1], offsets[2]
        );
    } else {
        text.push_str(";Home offset (mm):\nM206 ");
        for h in es.homing.iter().filter(|h| h.pin_info.is_some()) {
            let _ = write!(text, "{}{:.2} ", h.axis, f64::from(h.home_offset));
        }
        text.push('\n');
    }
    let t = es.common.trim;
    if t.iter().any(|v| *v != 0.0) {
        let _ = write!(
            text,
            ";Trim (mm):\nM666 X{:.4} Y{:.4} Z{:.4}\n",
            f64::from(t[0]),
            f64::from(t[1]),
            f64::from(t[2])
        );
    }
    if es.common.delta || es.common.scara {
        let _ = write!(text, ";Max Z\nM665 Z{:.3}\n", f64::from(es.homing[2].homing_position));
    }
    text
}

/// M306 (non rotary): homing offset from the current machine position; the axis must be homed again.
fn set_homing_offset(es: &mut Endstops, b: &mut Board, gc: &Gcode, reply: &mut Reply) {
    let pos = b.machine_xyz();
    for (i, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
        let Some(v) = gc.arg(c) else { continue };
        if !es.homing[i].homed {
            reply.print(format!("error: Axis {c} must be homed before setting Homing offset\n"));
            return;
        }
        es.homing[i].home_offset += b.robot.to_mm(v) - pos[i];
        es.homing[i].homed = false;
    }
    b.motion.set_homed(es.is_homed());
    let o: [f64; 3] = std::array::from_fn(|i| f64::from(es.homing[i].home_offset));
    reply.print(format!(
        "// Homing Offset: X {:5.3} Y {:5.3} Z {:5.3} will take effect next home\n",
        o[0], o[1], o[2]
    ));
}

/// M306 on a rotary delta: theta offsets from the current actuator angles.
fn rotary_delta_m306(es: &mut Endstops, b: &mut Board, gc: &Gcode, reply: &mut Reply) {
    let act = b.motion.executed_actuator_position();
    let mut angle: [f32; 3] = std::array::from_fn(|i| act[i] as f32);
    let mut theta: [f32; 3] = std::array::from_fn(|i| es.homing[i].home_offset);
    let mut count = 0;
    for (i, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
        if let Some(v) = gc.arg(c) {
            theta[i] += v - angle[i];
            angle[i] = v;
            count += 1;
        }
    }
    for (h, t) in es.homing.iter_mut().zip(theta) {
        h.home_offset = t;
    }
    if count == 3 || gc.arg('R').is_some_and(|r| r != 0.0) {
        let values: Vec<(usize, f64)> = (0..3).map(|i| (i, f64::from(angle[i]))).collect();
        b.motion.reset_actuator_position(&values);
        reply.print("NOTE: actuator position reset\n");
    } else {
        reply.print("NOTE: actuator position NOT reset\n");
    }
    let t = theta.map(f64::from);
    reply.print(format!("Theta Offset: X {:8.5} Y {:8.5} Z {:8.5}\n", t[0], t[1], t[2]));
}

/// Halt: the firmware's Endstops has no `on_halt` handler (a homing cycle in progress notices the halt).
pub fn on_halt(_b: &mut Board) {}

/// Unhalt (M999, `$X`): the kill button may re-latch the halt (toggle mode with the button still down).
pub fn on_unhalt(b: &mut Board) {
    super::kill::after_unhalt(b);
}

const LIMIT_PERIOD_US: u64 = 10_000;

/// A new override wakes a sleeping poller. Repeated edges never postpone a sample.
pub(super) fn on_input(b: &mut Board, pin: u8) {
    let Some(es) = b.modules.endstops.as_mut() else { return };
    if es.limit_enabled && es.next_limit_us.is_none()
        && es.endstops.iter().any(|e| e.limit_enable && e.pin.index == pin)
    {
        es.next_limit_us = Some(bench::next_tick(b.io.now_us, LIMIT_PERIOD_US));
    }
}

pub(super) fn next_tick_us(b: &Board) -> Option<u64> {
    b.modules.endstops.as_ref()?.next_limit_us
}

pub(super) fn tick(b: &mut Board) {
    if next_tick_us(b).is_some_and(|at| at <= b.io.now_us) {
        on_board(b, |es, b| {
            check_limits(es, b);
            // Once all limits are clear and observed, a poll cannot change the
            // result until another override arrives. Avoid splitting long moves.
            let needed = es.status == Status::LimitTriggered || es.endstops.iter().any(|e| {
                e.limit_enable
                    && (b.io.pins.awaiting_read(e.pin.index)
                        || b.io.pins.level(e.pin.index) != e.pin.inverted)
            });
            es.next_limit_us = needed.then(|| bench::next_tick(b.io.now_us, LIMIT_PERIOD_US));
        });
    }
}

/// Endstops::check_limits runs on the 100 Hz slow ticker, including after a halt.
fn check_limits(es: &mut Endstops, b: &mut Board) {
    let threshold = es.common.debounce_ms;
    if es.status == Status::LimitTriggered {
        let mut clear = true;
        for e in es.endstops.iter_mut().filter(|e| e.limit_enable) {
            if b.io.pins.get(&e.pin) {
                e.debounce = 0.0;
                return;
            }
            if e.debounce < threshold {
                e.debounce += 10.0;
                clear = false;
            }
        }
        if clear {
            es.status = Status::NotHoming;
            b.broadcast("// NOTICE hard limits are now enabled\n");
        }
        return;
    }
    if es.status != Status::NotHoming {
        return;
    }
    for e in es.endstops.iter_mut().filter(|e| e.limit_enable) {
        let Some(negative) = b.motion.motor_negative(e.axis_index) else { continue };
        // The pinned hard-limit code retains the counter on an inactive sample.
        if !b.io.pins.get(&e.pin) {
            continue;
        }
        if e.debounce < threshold {
            e.debounce += 10.0;
            continue;
        }
        let sign = if negative { '+' } else { '-' };
        let axis = e.axis;
        b.halt();
        b.broadcast(&format!("ALARM: Hard limit {sign}{axis} was hit\n"));
        b.broadcast("// WARNING hard limits are disabled until all have been cleared\n");
        es.status = Status::LimitTriggered;
        e.debounce = 0.0;
        return;
    }
}
