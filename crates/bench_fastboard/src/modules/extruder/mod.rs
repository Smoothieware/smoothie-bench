//! Extruders (`[extruder.<name>]`, `Extruder.cpp`): tool selection (`T<n>` arrives as `M6 T<n>`), tool offsets,
//! E scaling (volumetric `M200`, flow `M221`), volumetric rate limit, firmware retract (`G10`/`G11`), the
//! extruder parts of `M92`, `M114`, `M203`, `M204`, `M207`, `M208`, `M500`, and the Tool record the firmware
//! adapter emits for every `M6` with a `T` word.
//!
//! Each extruder drives actuator `3 + tool_id`; the motion module already marks those actuators as extruders and
//! owns their steps per mm, rates and accelerations. The E scale is per axis in [`crate::motion::Motion`]
//! (`set_axis_scale`), where the firmware has one global scale function pointing at the selected extruder; with
//! one extruder active at a time the result is the same.
//!
//! Differences: `M221 S0` (flow 0) is refused by the motion module's scale (it keeps the previous scale), where
//! the firmware rescales the E milestone to 0.
use super::Handled;
use crate::cfg::{self, Cfg, Keys};
use crate::cfmt;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::{CommandLetter, Gcode};
use crate::motion::{LineRequest, Motion};
use crate::robot::TagInfo;
use std::fmt::Write as _;

#[cfg(test)]
mod tests;

/// `PI` of `Extruder.cpp` (3.14159265358979, the same `f32`).
const PI: f32 = std::f32::consts::PI;

/// One extruder.
#[allow(clippy::struct_excessive_bools)] // Independent firmware flags (Extruder.cpp members).
#[derive(Debug, Clone)]
struct Extruder {
    tool_id: i32,
    offset: [f32; 3],
    filament_diameter: f32,
    retract_length: f32,
    /// mm/s (the config value is used as is, M207 F is divided by 60).
    retract_feedrate: f32,
    retract_recover_length: f32,
    retract_recover_feedrate: f32,
    retract_zlift_length: f32,
    /// mm/s.
    retract_zlift_feedrate: f32,
    volumetric_multiplier: f32,
    flow_multiplier: f32,
    max_volumetric_rate: f32,
    /// Actuator / axis index (3..).
    motor: usize,
    selected: bool,
    retracted: bool,
    cancel_zlift_restore: bool,
    g92e0_detected: bool,
}

/// What a firmware retract command must queue.
#[derive(Debug, Clone, Copy, PartialEq)]
enum RetractMoves {
    /// Duplicate G10 / G11: nothing.
    None,
    /// G10: E by `e` at `e_rate`, then Z up by `z` at `z_rate` when `z > 0`.
    Retract { motor: usize, e: f64, e_rate: f64, z: f64, z_rate: f64 },
    /// G11: Z down by `z` first when `z > 0`, then E; `restore` keeps the E position (G92 E0 hack).
    Unretract { motor: usize, e: f64, e_rate: f64, z: f64, z_rate: f64, restore: bool },
}

impl Extruder {
    /// `Extruder::configure(cr, m)`; `None` when the firmware refuses it.
    fn configure(keys: &Keys, axis_count: usize, log: &mut Vec<String>) -> Option<Self> {
        let tool_id = cfg::int(keys, "tool_id", 0) as i32;
        let filament_diameter = cfg::float(keys, "filament_diameter", 0.0);
        let index = 3 + i64::from(tool_id);
        if !(0..axis_count as i64).contains(&index) {
            log.push("ERROR: Extruder motor has not been defined in Robot (delta and/or epsilon)\n".into());
            return None;
        }
        if index < 3 {
            return None;
        }
        Some(Self {
            tool_id,
            offset: [
                cfg::float(keys, "x_offset", 0.0),
                cfg::float(keys, "y_offset", 0.0),
                cfg::float(keys, "z_offset", 0.0),
            ],
            filament_diameter,
            retract_length: cfg::float(keys, "retract_length", 3.0),
            retract_feedrate: cfg::float(keys, "retract_feedrate", 45.0),
            retract_recover_length: cfg::float(keys, "retract_recover_length", 0.0),
            retract_recover_feedrate: cfg::float(keys, "retract_recover_feedrate", 30.0),
            retract_zlift_length: cfg::float(keys, "retract_zlift_length", 0.0),
            retract_zlift_feedrate: cfg::float(keys, "retract_zlift_feedrate", 6000.0) / 60.0,
            volumetric_multiplier: volumetric(filament_diameter),
            flow_multiplier: 1.0,
            max_volumetric_rate: 0.0,
            motor: index as usize,
            selected: false,
            retracted: false,
            cancel_zlift_restore: false,
            g92e0_detected: false,
        })
    }

    /// `get_e_scale`.
    fn e_scale(&self) -> f32 {
        self.volumetric_multiplier * self.flow_multiplier
    }

    /// The M-code addresses this extruder: selected without `P`, or `P` equal to its tool id.
    fn targeted(&self, gc: &Gcode) -> bool {
        match gc.arg('P') {
            Some(p) => p as i32 == self.tool_id,
            None => self.selected,
        }
    }

    /// `check_max_speeds`.
    fn check_max_speeds(&self, delta: f32, isecs: f32) -> f32 {
        if self.max_volumetric_rate > 0.0 && self.filament_diameter > 0.01 {
            let v = delta * isecs;
            if v > self.max_volumetric_rate {
                return self.max_volumetric_rate / v;
            }
        }
        1.0
    }

    /// The firmware retract part of `handle_gcode` (state change and the moves to queue).
    fn retract(&mut self, code: u16) -> RetractMoves {
        if code == 10 && !self.retracted {
            self.retracted = true;
            self.cancel_zlift_restore = false;
            self.g92e0_detected = false;
            RetractMoves::Retract {
                motor: self.motor,
                e: f64::from(-self.retract_length / self.e_scale()),
                e_rate: f64::from(self.retract_feedrate),
                z: f64::from(self.retract_zlift_length),
                z_rate: f64::from(self.retract_zlift_feedrate),
            }
        } else if code == 11 && self.retracted {
            self.retracted = false;
            let z = if self.cancel_zlift_restore { 0.0 } else { f64::from(self.retract_zlift_length) };
            RetractMoves::Unretract {
                motor: self.motor,
                e: f64::from((self.retract_length + self.retract_recover_length) / self.e_scale()),
                e_rate: f64::from(self.retract_recover_feedrate),
                z,
                z_rate: f64::from(self.retract_zlift_feedrate),
                restore: self.g92e0_detected,
            }
        } else {
            RetractMoves::None
        }
    }

    /// The `M500` lines.
    fn m500(&self, motion: &Motion, reply: &mut Reply) {
        let report = motion.settings_report();
        let m = self.motor;
        let p = self.tool_id;
        reply.print(format!(";E Steps per mm:\nM92 E{:.4} P{p}\n", report.steps_per_mm[m] as f32));
        reply.print(format!(";E Filament diameter:\nM200 D{:.4} P{p}\n", self.filament_diameter));
        reply.print(format!(
            ";E retract length, feedrate:\nM207 S{:.4} F{:.4} Z{:.4} Q{:.4} P{p}\n",
            self.retract_length,
            self.retract_feedrate * 60.0,
            self.retract_zlift_length,
            self.retract_zlift_feedrate * 60.0
        ));
        reply.print(format!(
            ";E retract recover length, feedrate:\nM208 S{:.4} F{:.4} P{p}\n",
            self.retract_recover_length,
            self.retract_recover_feedrate * 60.0
        ));
        let acceleration = report.actuator_acceleration[m].unwrap_or(-1.0) as f32;
        reply.print(format!(";E acceleration mm/sec/sec:\nM204 E{acceleration:.4} P{p}\n"));
        reply.print(format!(
            ";E max feed rate mm/sec:\nM203 E{:.4} P{p}\n",
            report.actuator_max_rate[m] as f32
        ));
        if self.max_volumetric_rate > 0.0 {
            reply.print(format!(
                ";E max volumetric rate mm^3/sec:\nM203 V{:.4} P{p}\n",
                self.max_volumetric_rate
            ));
        }
    }

    /// `handle_mcode` for M92, M200, M203, M204, M207, M208, M221 and M500 (M114 is [`Extruders::position_text`]).
    fn mcode(&mut self, gc: &Gcode, motion: &mut Motion, reply: &mut Reply) -> bool {
        let m = self.motor;
        match gc.code {
            92 if self.targeted(gc) => {
                let mut spm = motion.steps_per_mm()[m] as f32;
                if let Some(e) = gc.arg('E') {
                    spm = e;
                    motion.set_steps_per_mm(m, f64::from(e));
                }
                reply.append_nl = true;
                reply.print(format!("E:{} ", cfmt::f(spm)));
            }
            200 if self.targeted(gc) => {
                if let Some(d) = gc.arg('D') {
                    self.filament_diameter = d;
                    self.volumetric_multiplier = volumetric(d);
                    motion.set_axis_scale(m, f64::from(self.e_scale()));
                } else if self.filament_diameter > 0.01 {
                    reply.print(format!("Filament Diameter: {}\n", cfmt::f(self.filament_diameter)));
                } else {
                    reply.print("Volumetric extrusion is disabled\n");
                }
            }
            203 if self.targeted(gc) => {
                if gc.args.is_empty() {
                    let rate = motion.settings_report().actuator_max_rate[m];
                    reply.append_nl = true;
                    reply.print(format!(
                        "E:{} V:{}",
                        cfmt::xg(rate),
                        cfmt::xg(f64::from(self.max_volumetric_rate))
                    ));
                } else {
                    if let Some(e) = gc.arg('E') {
                        motion.set_actuator_max_rate(m, f64::from(e));
                    }
                    if let Some(v) = gc.arg('V') {
                        self.max_volumetric_rate = v;
                    }
                }
            }
            204 if gc.has('E') && self.targeted(gc) => {
                motion.set_actuator_acceleration(m, gc.arg('E').map(f64::from));
            }
            207 if self.targeted(gc) => {
                if let Some(s) = gc.arg('S') {
                    self.retract_length = s;
                }
                if let Some(f) = gc.arg('F') {
                    self.retract_feedrate = f / 60.0;
                }
                if let Some(z) = gc.arg('Z') {
                    self.retract_zlift_length = z;
                }
                if let Some(q) = gc.arg('Q') {
                    self.retract_zlift_feedrate = q / 60.0;
                }
            }
            208 if self.targeted(gc) => {
                if let Some(s) = gc.arg('S') {
                    self.retract_recover_length = s;
                }
                if let Some(f) = gc.arg('F') {
                    self.retract_recover_feedrate = f / 60.0;
                }
            }
            221 if self.selected => {
                if gc.args.is_empty() {
                    reply.print(format!("Flow rate at {:6.2} %\n", self.flow_multiplier * 100.0));
                } else if let Some(s) = gc.arg('S') {
                    self.flow_multiplier = s / 100.0;
                    motion.set_axis_scale(m, f64::from(self.e_scale()));
                }
            }
            500 => self.m500(motion, reply),
            _ => return false,
        }
        true
    }
}

/// Volumetric multiplier for a filament diameter (1 when volumetric extrusion is off).
fn volumetric(diameter: f32) -> f32 {
    if diameter > 0.01 {
        1.0 / ((diameter / 2.0).powi(2) * PI)
    } else {
        1.0
    }
}

/// All extruders, in the firmware's order (instance name order).
#[derive(Debug, Clone, Default)]
pub struct Extruders {
    list: Vec<Extruder>,
    /// Instance names of the configured extruders (`Module::registry` group `extruder`).
    names: Vec<String>,
    /// `saved_position` E and `saved_selected` per extruder (`save_state`); zero and not selected until the first
    /// save, like the firmware's freshly allocated members.
    saved: Vec<(f64, bool)>,
}

impl Extruders {
    /// From `[extruder]` (`Extruder::configure(cr)`): the first enabled extruder is selected; volumetric scales go
    /// to the motion module.
    pub fn configure(cfg: &Cfg, motion: &mut Motion, log: &mut Vec<String>) -> Self {
        let subs = cfg.sub_sections("extruder");
        if subs.is_empty() {
            log.push("INFO: configure-extruder: no extuder section found\n".into());
            return Self::default();
        }
        let mut list: Vec<Extruder> = Vec::new();
        let mut names = Vec::new();
        for (name, keys) in subs {
            if !cfg::boolean(&keys, "enable", false) {
                continue;
            }
            let Some(mut extruder) = Extruder::configure(&keys, motion.axis_count(), log) else { continue };
            extruder.selected = list.is_empty();
            let scale = extruder.e_scale();
            if (scale - 1.0).abs() > f32::EPSILON {
                motion.set_axis_scale(extruder.motor, f64::from(scale));
            }
            list.push(extruder);
            names.push(name);
        }
        match list.len() {
            0 => {}
            1 => log.push("INFO: configure-extruder: NOTE: One extruder configured and enabled\n".into()),
            n => log.push(format!("INFO: configure-extruder: NOTE: {n} extruders configured and enabled\n")),
        }
        Self { saved: vec![(0.0, false); list.len()], list, names }
    }

    /// Instance names, ascending (`modules`).
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The selected extruders' part of an M114 line: ` E:%1.4f ` for subcodes 0 (last milestone), 1 (realtime,
    /// unscaled) and 3 (realtime actuator position); empty otherwise.
    pub fn position_text(&self, b: &Board, subcode: u16) -> String {
        self.position_from(b.motion.milestone(), &b.motion.executed_actuator_position(), subcode)
    }

    /// [`Self::position_text`] from the axis milestone and the executed actuator positions.
    fn position_from(&self, milestone: &[f64], actuators: &[f64], subcode: u16) -> String {
        let mut text = String::new();
        for e in self.list.iter().filter(|e| e.selected) {
            let value = match subcode {
                0 => milestone.get(e.motor).copied().unwrap_or(0.0) as f32,
                1 => actuators.get(e.motor).copied().unwrap_or(0.0) as f32 / e.e_scale(),
                3 => actuators.get(e.motor).copied().unwrap_or(0.0) as f32,
                _ => continue,
            };
            let _ = write!(text, " E:{value:.4} ");
        }
        text
    }

    /// `M6 T<t>` before the wait: deselects the other extruders; returns the extruder to select (after the
    /// queue drains), if tool `t` exists and is not selected yet.
    fn tool_change(&mut self, t: i32) -> Option<usize> {
        let mut select = None;
        for (i, e) in self.list.iter_mut().enumerate() {
            if e.tool_id == t {
                if !e.selected {
                    select = Some(i);
                }
            } else {
                e.selected = false;
            }
        }
        select
    }

    /// Selects extruder `i`; returns its tool offset (for the Robot).
    fn select(&mut self, i: usize) -> [f32; 3] {
        let e = &mut self.list[i];
        e.selected = true;
        e.offset
    }

    /// `request("save_state")` (suspend): E position and selection of every extruder.
    pub fn save_state(&mut self, motion: &Motion) {
        self.saved = self
            .list
            .iter()
            .map(|e| (motion.milestone().get(e.motor).copied().unwrap_or(0.0), e.selected))
            .collect();
    }

    /// `request("restore_state")` (resume): `reset_axis_position` of the saved E and the saved selection.
    pub fn restore_state(&mut self, motion: &mut Motion) {
        for (e, (position, selected)) in self.list.iter_mut().zip(&self.saved) {
            motion.reset_axis_position(&[(e.motor, *position)]);
            e.selected = *selected;
        }
    }

    /// Actuator index (3..) of the selected extruder (`Robot::get_active_extruder`: the lowest selected motor).
    pub fn active_actuator(&self) -> Option<usize> {
        self.list.iter().filter(|e| e.selected).map(|e| e.motor).min()
    }

    /// `request("get_rate")` of the selected extruder: rate factor for a G1 with E (`delta_e` mm³ over a move
    /// of `1 / rate_per_travel` seconds); 1 without a volumetric limit.
    pub fn rate_factor(&self, delta_e: f32, rate_per_travel: f32) -> f32 {
        self.list.iter().find(|e| e.selected).map_or(1.0, |e| e.check_max_speeds(delta_e, rate_per_travel))
    }

    /// `G10 L1 P<n> X Y Z`: tool offset of tool `n - 1`; returns the new Robot tool offset when that tool is
    /// selected, and whether any extruder took it.
    fn set_tool_offset(&mut self, gc: &Gcode) -> (bool, Option<[f32; 3]>) {
        let Some(p) = gc.arg('P') else { return (false, None) };
        let mut handled = false;
        let mut robot = None;
        for e in self.list.iter_mut().filter(|e| p as i32 - 1 == e.tool_id) {
            for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                if let Some(v) = gc.arg(letter) {
                    e.offset[i] = v;
                }
            }
            if e.selected {
                robot = Some(e.offset);
            }
            handled = true;
        }
        (handled, robot)
    }

    /// `G0`/`G1` with Z and `G92` with E while retracted (selected extruders only).
    fn note_move(&mut self, gc: &Gcode) -> bool {
        let mut handled = false;
        for e in self.list.iter_mut().filter(|e| e.selected && e.retracted) {
            if gc.code <= 1 && gc.has('Z') {
                e.cancel_zlift_restore = true;
                handled = true;
            } else if gc.code == 92 && gc.has('E') {
                e.g92e0_detected = true;
                handled = true;
            }
        }
        handled
    }
}

/// G and M codes of the extruders (and the Tool record of `M6 T<n>`).
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    match (gc.letter, gc.code) {
        (CommandLetter::M, 6) => m6(ctx, gc).await,
        (CommandLetter::M, 114) => Ok(ctx.with(|b| {
            let text = b.modules.extruders.position_text(b, gc.subcode);
            if !text.is_empty() {
                reply.prepend_ok = true;
                reply.append_nl = true;
                reply.print(text);
            }
            b.modules.extruders.list.iter().any(|e| e.selected)
        })),
        (CommandLetter::M, 92 | 200 | 203 | 204 | 207 | 208 | 221 | 500) => Ok(ctx.with(|b| {
            let Board { modules, motion, .. } = &mut *b;
            let mut handled = false;
            for e in &mut modules.extruders.list {
                handled |= e.mcode(gc, motion, reply);
            }
            handled
        })),
        (CommandLetter::G, 10) if gc.has('L') => Ok(ctx.with(|b| {
            if gc.arg('L').map(|l| l as i32) != Some(1) {
                return false;
            }
            let (handled, offset) = b.modules.extruders.set_tool_offset(gc);
            if let Some(offset) = offset {
                b.robot.tool_offset = offset;
            }
            handled
        })),
        (CommandLetter::G, 10 | 11) if !gc.has('L') => retract(ctx, gc.code).await,
        (CommandLetter::G, 0 | 1 | 92) => Ok(ctx.with(|b| b.modules.extruders.note_move(gc))),
        _ => Ok(false),
    }
}

/// `handle_M6` of every extruder, then the adapter's Tool record.
async fn m6(ctx: &Ctx, gc: &Gcode) -> Handled {
    let Some(t) = gc.arg('T') else { return Ok(false) };
    let t = t as i32;
    // `has_t()`: only a bare `T<n>` selects; `M6 T1` is unhandled, as in the firmware. The adapter records any T.
    let (count, select) = if gc.tool_word {
        ctx.with(|b| (b.modules.extruders.list.len(), b.modules.extruders.tool_change(t)))
    } else {
        (0, None)
    };
    if let Some(i) = select {
        ctx.wait_idle().await;
        ctx.with(|b| b.robot.tool_offset = b.modules.extruders.select(i));
    }
    ctx.with(|b| {
        let now = b.io.now_us;
        b.io.channel.tool(now, t as i16);
    });
    Ok(count > 0)
}

/// `G10` / `G11` without `L`: firmware retract and unretract of the selected extruders.
async fn retract(ctx: &Ctx, code: u16) -> Handled {
    let count = ctx.with(|b| b.modules.extruders.list.len());
    let mut handled = false;
    for i in 0..count {
        let plan = ctx.with(|b| {
            let e = &mut b.modules.extruders.list[i];
            e.selected.then(|| e.retract(code))
        });
        let Some(plan) = plan else { continue };
        handled = true;
        match plan {
            RetractMoves::None => {}
            RetractMoves::Retract { motor, e, e_rate, z, z_rate } => {
                delta_move(ctx, motor, e, e_rate).await?;
                if z > 0.0 {
                    delta_move(ctx, 2, z, z_rate).await?;
                }
            }
            RetractMoves::Unretract { motor, e, e_rate, z, z_rate, restore } => {
                if z > 0.0 {
                    delta_move(ctx, 2, -z, z_rate).await?;
                }
                let saved = ctx.with(|b| b.motion.milestone().get(motor).copied().unwrap_or(0.0));
                delta_move(ctx, motor, e, e_rate).await?;
                if restore {
                    ctx.with(|b| b.motion.reset_axis_position(&[(motor, saved)]));
                }
            }
        }
    }
    Ok(handled)
}

/// `Robot::delta_move` of one axis: a seek (no laser) without segmentation; ignored while halted or at rate 0.
async fn delta_move(ctx: &Ctx, axis: usize, delta: f64, rate_mm_s: f64) -> Handled {
    let result = ctx.with(|b| {
        if b.halted || rate_mm_s <= 0.0 {
            return Ok(false);
        }
        let mut target = b.motion.milestone().to_vec();
        if let Some(value) = target.get_mut(axis) {
            *value += delta;
        }
        let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek: true });
        b.motion.append_line(&LineRequest { target, rate_mm_s, seek: true, no_segmentation: true, tag })
    });
    crate::robot::gcodes::finish_move(ctx, result).await
}
