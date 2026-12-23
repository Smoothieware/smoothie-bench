//! Robot M-code handlers (`Robot::handle_mcodes`) plus the CommandShell M-codes M20 and M115.
use crate::cfmt;
use crate::engine::clock::enable_motors;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::modules::{self, Handled};
use std::fmt::Write as _;

/// Letter of actuator `i` (`X Y Z A B C`).
pub fn axis_letter(i: usize) -> char {
    if i < 3 {
        char::from(b'X' + i as u8)
    } else {
        char::from(b'A' + (i - 3) as u8)
    }
}

/// M-codes of the Robot and the CommandShell.
pub async fn handle(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    match gc.code {
        2 => end_program(ctx).await,
        30 if ctx.with(|b| b.grbl) => end_program(ctx).await,
        // Outside grbl mode M30 does nothing here (`M30 name` became `rm name` in the console).
        30 => Ok(true),
        909 => {
            ctx.with(|b| m909(b, gc, reply));
            Ok(true)
        }
        911 => {
            ctx.with(|b| m911(b, gc, reply));
            Ok(true)
        }
        3 => {
            if let Some(s) = gc.arg('S') {
                ctx.with(|b| b.robot.s_value = s);
            }
            Ok(true)
        }
        5 => {
            ctx.with(|b| b.robot.s_value = 0.0);
            Ok(true)
        }
        17 => {
            ctx.with(|b| enable_motors(b, true));
            Ok(true)
        }
        18 if !gc.args.is_empty() => {
            ctx.wait_idle().await;
            ctx.with(|b| {
                let n = b.motion.axis_count();
                let active = modules::active_extruder(b);
                let pins = b.robot.enable_pins.clone();
                for (i, spec) in pins.iter().enumerate().take(n) {
                    if gc.has(axis_letter(i)) || (gc.has('E') && active == Some(i)) {
                        b.io.set_logical(spec, false);
                    }
                }
            });
            Ok(true)
        }
        18 | 84 => {
            ctx.wait_idle().await;
            ctx.with(|b| {
                enable_motors(b, false);
                modules::clear_homed(b);
            });
            Ok(true)
        }
        20 => Ok(m20(ctx, reply)),
        82 | 83 => {
            ctx.with(|b| b.robot.e_absolute = gc.code == 82);
            Ok(true)
        }
        92 => {
            ctx.with(|b| {
                let report = b.motion.settings_report();
                let mut text = String::new();
                for i in 0..b.motion.axis_count() {
                    if report.is_extruder[i] {
                        continue;
                    }
                    let letter = axis_letter(i);
                    let mut value = report.steps_per_mm[i];
                    if let Some(v) = gc.arg(letter) {
                        value = f64::from(b.robot.to_mm(v));
                        b.motion.set_steps_per_mm(i, value);
                    }
                    let _ = write!(text, "{letter}:{} ", cfmt::f(value as f32));
                }
                reply.print(text);
                reply.append_nl = true;
            });
            Ok(true)
        }
        114 => {
            ctx.with(|b| {
                // The extruder module's own M114 handler appends the ` E:` part (as in the firmware).
                let text = super::report::position(b, gc.subcode, true);
                reply.prepend_ok = true;
                reply.append_nl = true;
                reply.print(text);
            });
            Ok(true)
        }
        115 => {
            ctx.with(|b| reply.print(super::report::m115(b)));
            Ok(true)
        }
        120 => {
            ctx.with(|b| b.robot.push_state());
            Ok(true)
        }
        121 => {
            ctx.with(|b| b.robot.pop_state());
            Ok(true)
        }
        203 => {
            ctx.with(|b| m203(b, gc, reply));
            Ok(true)
        }
        204 => {
            ctx.with(|b| {
                if let Some(s) = gc.arg('S') {
                    b.motion.set_acceleration(f64::from(s.max(1.0)));
                }
                let report = b.motion.settings_report();
                for i in 0..b.motion.axis_count() {
                    if report.is_extruder[i] {
                        continue;
                    }
                    if let Some(a) = gc.arg(axis_letter(i)) {
                        b.motion.set_actuator_acceleration(i, (a > 0.0).then_some(f64::from(a)));
                    }
                }
            });
            Ok(true)
        }
        205 => {
            ctx.with(|b| {
                let x = gc.arg('X').map(|v| f64::from(v.max(0.0)));
                let z = gc.arg('Z').map(|v| if v <= -1.0 { -1.0 } else { f64::from(v) });
                let s = gc.arg('S').map(|v| f64::from(v.max(0.0)));
                b.motion.set_junction(x, z, s);
            });
            Ok(true)
        }
        220 => {
            ctx.with(|b| match gc.arg('S') {
                Some(f) => b.robot.seconds_per_minute = 6000.0 / f.clamp(10.0, 1000.0),
                None => {
                    reply.print(format!("Speed factor at {:6.2} %\n", 6000.0 / b.robot.seconds_per_minute));
                }
            });
            Ok(true)
        }
        400 => {
            ctx.wait_idle().await;
            Ok(true)
        }
        425 => {
            // Robot::handle_backlash.
            ctx.with(|b| {
                if let Some(p) = gc.arg('P') {
                    b.motion.set_backlash_enabled(p != 0.0);
                }
                let enabled = b.motion.backlash().0;
                let mut text =
                    format!("Backlash compensation is {}\n", if enabled { "Enabled" } else { "Disabled" });
                for i in 0..b.motion.axis_count() {
                    if let Some(v) = gc.arg(axis_letter(i)) {
                        b.motion.set_backlash_mm(i, v);
                    }
                    let mm = b.motion.backlash().1[i];
                    let _ = write!(
                        text,
                        "{}{} ({}) ",
                        axis_letter(i),
                        cfmt::xf(f64::from(mm), 5),
                        u8::from(enabled)
                    );
                }
                text.push_str("\nNote these values are not saved with M500\n");
                reply.print(text);
            });
            Ok(true)
        }
        500 => {
            ctx.with(|b| reply.print(super::report::m500(b, gc.subcode)));
            Ok(true)
        }
        665 => {
            ctx.with(|b| {
                let s = gc.arg('S').map(f64::from);
                // `else if`: S wins over U.
                let u = if s.is_some() { None } else { gc.arg('U').map(f64::from) };
                if s.is_some() || u.is_some() {
                    b.motion.set_segmentation(s, u);
                }
                // The arm options print first (each "%c: %8.4f ", newline at the end of the reply); S and U are
                // not options.
                let mut options: Vec<(char, f32)> =
                    gc.args.iter().copied().filter(|(l, _)| !matches!(l, 'S' | 'U')).collect();
                // `arm_options_t` is a map: the last value of a repeated letter wins, keys ascend.
                options.reverse();
                options.sort_by_key(|(l, _)| *l);
                options.dedup_by_key(|(l, _)| *l);
                let current = b.motion.set_arm_options(&options);
                for (letter, value) in &current {
                    reply.print(format!("{letter}: {} ", crate::cfmt::xfw(*value, 8, 4)));
                    reply.append_nl = true;
                }
                if let Some(s) = s {
                    reply.print(format!("Delta segments set to {} segs/sec\n", crate::cfmt::xfw(s, 8, 4)));
                } else if let Some(u) = u {
                    reply.print(format!("mm per line segment set to {}\n", crate::cfmt::xfw(u, 8, 4)));
                }
            });
            Ok(true)
        }
        _ => Ok(false),
    }
}

async fn end_program(ctx: &Ctx) -> Handled {
    ctx.wait_idle().await;
    ctx.with(|b| {
        b.robot.wcs = 0;
        b.robot.absolute = true;
        b.robot.seconds_per_minute = 60.0;
    });
    Ok(true)
}

fn m20(ctx: &Ctx, reply: &mut Reply) -> bool {
    ctx.with(|b| {
        if b.grbl {
            return false;
        }
        for frame in b.sd.m20_listing().frames {
            reply.print(String::from_utf8_lossy(&frame));
        }
        true
    })
}

fn m203(b: &mut crate::engine::Board, gc: &Gcode, reply: &mut Reply) {
    let report = b.motion.settings_report();
    let n = b.motion.axis_count();
    if gc.args.is_empty() {
        let mut text = String::new();
        for i in 0..3 {
            let v = if gc.subcode == 0 { report.axis_max_speed[i] } else { report.actuator_max_rate[i] };
            let _ = write!(text, " {}:{} ", axis_letter(i), cfmt::xg(v));
        }
        if gc.subcode == 1 {
            for i in 3..n {
                if !report.is_extruder[i] {
                    let _ = write!(text, " {}:{} ", axis_letter(i), cfmt::xg(report.actuator_max_rate[i]));
                }
            }
        } else {
            let _ = write!(
                text,
                " S:{} P:{} ",
                cfmt::xg(f64::from(b.robot.seek_rate / 60.0)),
                cfmt::xg(report.max_speed)
            );
        }
        reply.print(text);
        reply.append_nl = true;
        return;
    }
    for i in 0..3 {
        if let Some(v) = gc.arg(axis_letter(i)) {
            match gc.subcode {
                0 => b.motion.set_max_rate(i, f64::from(v)),
                1 => b.motion.set_actuator_max_rate(i, f64::from(v)),
                _ => {}
            }
        }
    }
    if gc.subcode == 0 {
        if let (true, Some(s)) = (b.robot.compliant_seek, gc.arg('S')) {
            b.robot.seek_rate = s * 60.0;
        }
        if let Some(p) = gc.arg('P') {
            b.motion.set_max_speed(f64::from(p));
        }
    }
    if gc.subcode == 1 {
        for i in 3..n {
            if report.is_extruder[i] {
                continue;
            }
            if let Some(v) = gc.arg(axis_letter(i)) {
                b.motion.set_actuator_max_rate(i, f64::from(v));
            }
        }
    }
}

/// `Robot::handle_M909`: the bench's boards have external drivers (no TMC driver object), so the microsteps
/// cannot change and read back as 0; the message is printed all the same. With M909.1 the firmware would then
/// scale steps/mm by `microsteps / 0` (infinity) and `check_max_actuator_speeds` would warn and set that
/// actuator's max rate to 0; the fast board prints the same lines but keeps the steps/mm and the rate.
fn m909(b: &mut Board, gc: &Gcode, reply: &mut Reply) {
    let mut broken = Vec::new();
    for i in 0..b.motion.axis_count() {
        let axis = axis_letter(i);
        let Some(v) = gc.arg(axis) else { continue };
        #[allow(clippy::cast_possible_truncation)]
        let microsteps = v as i32 as u32;
        reply.print(format!("microsteps for {axis} temporarily changed to: 1/{microsteps}\n"));
        if gc.subcode == 1 && microsteps != 0 {
            reply.print(format!("steps/mm for {axis} temporarily changed to: inf\n"));
            b.unsupported("M909.1 without a TMC driver (the firmware sets steps/mm to infinity)");
            broken.push(i);
        }
    }
    for i in broken {
        reply.print(format!(
            "WARNING: actuator {i} rate exceeds base_stepping_frequency * ..._steps_per_mm: inf, setting to 0.000000\n"
        ));
    }
}

/// `Robot::handle_M911` with no TMC driver on any motor: `dump_status`, `set_raw_register` and `set_options`
/// do nothing (VMOT is never switched on in the bench).
fn m911(b: &mut Board, gc: &Gcode, reply: &mut Reply) {
    let motors = b.motion.axis_count();
    if gc.subcode <= 1 {
        if gc.args.is_empty() && gc.subcode == 0 {
            let mut text = String::from("VMOT is off\n");
            for i in 0..motors {
                let _ = write!(text, "Motor {i} ({})...\n\n", axis_letter(i));
            }
            reply.print(text);
        }
        return;
    }
    #[allow(clippy::cast_possible_truncation)]
    let p = gc.arg('P').map_or(-1, |v| v as i32);
    let Ok(count) = i32::try_from(motors) else { return };
    if p >= count {
        return;
    }
    let range = if p < 0 { 0..count } else { p..p + 1 };
    if gc.subcode == 3 {
        for _ in range {
            reply.print("No options were recognised\n");
        }
    }
}
