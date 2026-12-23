//! Robot G-code handlers (`Robot::handle_gcodes`, `handle_motion_command`, `process_move`, `handle_G92`,
//! `handle_g28_g30`, `do_park`): G0-G4, G10 L2/L20, G17-G21, G28.x/G30.x park forms, G43/G49, G53-G59.3,
//! G90/G91, G92 family. M-codes go to [`super::mcodes`].
use super::{Robot, TagInfo, MAX_WCS};
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::{CommandLetter, Gcode};
use crate::modules::{self, Handled};
use crate::motion::{ArcPlane, ArcRequest, LineRequest, MoveError};

/// Every Robot handler for `gc`.
pub async fn handle(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    match gc.letter {
        CommandLetter::M => super::mcodes::handle(ctx, gc, reply).await,
        CommandLetter::G => handle_g(ctx, gc, reply).await,
        CommandLetter::T => Ok(false),
    }
}

async fn handle_g(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    match gc.code {
        0..=3 => motion_command(ctx, gc).await,
        33 if ctx.with(|b| b.io.channel.encoder.is_some()) => {
            if gc.subcode != 0 { return Err("Use Exact emulation for encoder-following G33.1".into()); }
            let pitch = gc.arg('K').ok_or("K argument required")?.abs();
            let z = gc.arg('Z').ok_or("Z axis required")?;
            if !pitch.is_finite() || pitch == 0.0 { return Err("K argument cannot be 0".into()); }
            ctx.wait_idle().await;
            let (_, _, turn, rpm) = ctx.with(|b| b.io.channel.encoder).ok_or("No spindle encoder")?;
            if rpm <= 0.0 { return Err("Spindle must be running".into()); }
            let limits = ctx.with(|b| b.motion.settings_report());
            let feed = f64::from(rpm * pitch) / 60.0;
            if [limits.axis_max_speed[2], limits.max_speed, limits.actuator_max_rate.get(2).copied().unwrap_or_default()]
                .into_iter().any(|limit| limit > 0.0 && feed > limit) {
                return Err("Current spindle speed and pitch exceed the Z feed limit".into());
            }
            ctx.wait_until(|b| b.halted || b.io.channel.encoder.is_none_or(|(_, _, n, speed)|
                n.wrapping_sub(turn) >= 2 || speed <= 0.0)).await;
            let speed = ctx.with(|b| b.io.channel.encoder.map_or(0.0, |sample| sample.3));
            if ctx.with(|b| b.halted) || (speed - rpm).abs() > rpm * 0.05 {
                return Err("Spindle speed stability was not within 5% tolerance".into());
            }
            let mut line = gc.clone();
            line.code = 1;
            line.args.clear();
            line.args.push(('Z', z));
            line.args.push(('F', rpm * pitch));
            let result = motion_command(ctx, &line).await;
            ctx.wait_idle().await;
            result
        }
        4 => {
            dwell(ctx, gc).await;
            Ok(true)
        }
        10 => Ok(ctx.with(|b| {
            let mpos = b.machine_xyz();
            g10(&mut b.robot, gc, mpos)
        })),
        17 => Ok(plane(ctx, ArcPlane::Xy)),
        18 => Ok(plane(ctx, ArcPlane::Zx)),
        19 => Ok(plane(ctx, ArcPlane::Yz)),
        20 | 21 => {
            ctx.with(|b| b.robot.inch_mode = gc.code == 20);
            Ok(true)
        }
        28 | 30 => g28_g30(ctx, gc, reply).await,
        43 => g43(ctx, gc).await,
        49 => {
            ctx.with(|b| b.robot.tool_offset = [0.0; 3]);
            Ok(true)
        }
        53 => {
            if gc.args.is_empty() {
                ctx.with(|b| b.robot.next_mcs = true);
            } else {
                reply.print("WARNING: G53 with args is not supported\n");
            }
            Ok(true)
        }
        54..=59 => {
            let index = if gc.code == 59 && gc.subcode > 0 {
                (5 + usize::from(gc.subcode)).min(MAX_WCS - 1)
            } else {
                usize::from(gc.code - 54)
            };
            ctx.with(|b| b.robot.wcs = index);
            Ok(true)
        }
        90 | 91 if gc.subcode == 0 => {
            ctx.with(|b| {
                b.robot.absolute = gc.code == 90;
                b.robot.e_absolute = gc.code == 90;
            });
            Ok(true)
        }
        92 => {
            ctx.with(|b| g92(b, gc));
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn plane(ctx: &Ctx, plane: ArcPlane) -> bool {
    ctx.with(|b| b.robot.plane = plane);
    true
}

/// `process_move` target in machine coordinates (all axes), or `None` when the word set is empty of motion.
fn move_target(b: &mut Board, gc: &Gcode) -> Vec<f64> {
    let r = &b.robot;
    let mut target: Vec<f64> = b.motion.milestone().to_vec();
    for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
        if let Some(word) = gc.arg(letter) {
            let p = r.to_mm(word);
            target[i] = if r.next_mcs {
                f64::from(p)
            } else if r.absolute {
                f64::from(r.wcs_to_mcs(i, p))
            } else {
                f64::from(p) + target[i]
            };
        }
    }
    if let (Some(e), Some(word)) = (modules::active_extruder(b), gc.arg('E')) {
        if e < target.len() {
            target[e] = if r.e_absolute { f64::from(word) } else { f64::from(word) + target[e] };
        }
    }
    let milestone = b.motion.milestone();
    for i in 3..target.len() {
        let letter = char::from(b'A' + (i - 3) as u8);
        if let Some(word) = gc.arg(letter) {
            target[i] = if r.absolute { f64::from(word) } else { f64::from(word) + milestone[i] };
        }
    }
    target
}

async fn motion_command(ctx: &Ctx, gc: &Gcode) -> Handled {
    let homed_ok = ctx.with(|b| !b.robot.must_be_homed || modules::is_homed(b));
    if !homed_ok {
        return Err("Must be homed before moving".to_owned());
    }
    if gc.code >= 2 && gc.has('R') {
        return Err("Radius mode not supported by G2 or G3".to_owned());
    }
    let result = ctx.with(|b| {
        let target = move_target(b, gc);
        let seek = gc.code == 0;
        let r = &mut b.robot;
        if let Some(f) = gc.arg('F') {
            let f = r.to_mm(f);
            if seek && !r.compliant_seek {
                r.seek_rate = f;
            } else {
                r.feed_rate = f;
            }
        }
        if let Some(s) = gc.arg('S') {
            r.s_value = s;
        }
        let rate = if seek {
            r.seek_rate / if r.compliant_seek { 60.0 } else { r.seconds_per_minute }
        } else {
            r.feed_rate / r.seconds_per_minute
        };
        let tag = r.tag(TagInfo { s_value: r.s_value, seek });
        r.next_mcs = false;
        if gc.code <= 1 {
            let request =
                LineRequest { target, rate_mm_s: f64::from(rate), seek, no_segmentation: false, tag };
            return b.motion.append_line(&request);
        }
        let words = match r.plane {
            ArcPlane::Xy => ['I', 'J'],
            ArcPlane::Zx => ['I', 'K'],
            ArcPlane::Yz => ['J', 'K'],
        };
        let offset = words.map(|w| f64::from(r.to_mm(gc.arg(w).unwrap_or(0.0))));
        let request = ArcRequest {
            target,
            offset,
            radius: offset[0].hypot(offset[1]),
            clockwise: gc.code == 2,
            plane: r.plane,
            rate_mm_s: f64::from(rate),
            tag,
        };
        b.motion.append_arc(&request)
    });
    finish_move(ctx, result).await
}

/// Waits for the queued milestones to enter the planner (the `ok` back-pressure), or reports the error.
pub async fn finish_move(ctx: &Ctx, result: Result<bool, MoveError>) -> Handled {
    match result {
        Ok(_) => {
            ctx.wait_queue_room().await;
            Ok(true)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// A raw machine-coordinate move of X Y Z (park, jog, `delta_move`): other axes stay.
pub async fn machine_move(
    ctx: &Ctx,
    xyz: [Option<f64>; 3],
    rate_mm_s: f64,
    relative: bool,
    seek: bool,
) -> Handled {
    let result = ctx.with(|b| {
        let mut target = b.motion.milestone().to_vec();
        for (i, value) in xyz.iter().enumerate() {
            if let Some(v) = value {
                target[i] = if relative { target[i] + v } else { *v };
            }
        }
        let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek });
        b.motion.append_line(&LineRequest { target, rate_mm_s, seek, no_segmentation: relative, tag })
    });
    finish_move(ctx, result).await
}

async fn dwell(ctx: &Ctx, gc: &Gcode) {
    let grbl = ctx.with(|b| b.grbl);
    let mut ms: u64 = match gc.arg('P') {
        Some(p) if grbl => (p * 1000.0).max(0.0) as u64,
        Some(p) => p.max(0.0) as i64 as u64,
        None => 0,
    };
    if let Some(s) = gc.arg('S') {
        ms += (s.max(0.0) as i64 as u64) * 1000;
    }
    if ms > 0 {
        ctx.wait_idle().await;
        ctx.sleep_us(ms * 1000, true).await;
    }
}

fn g10(r: &mut Robot, gc: &Gcode, mpos: [f32; 3]) -> bool {
    let l = gc.arg('L').map(|v| v as i32);
    let (Some(l @ (2 | 20)), Some(p)) = (l, gc.arg('P')) else { return false };
    let p = p as i32;
    let index = if p == 0 { r.wcs } else { (p - 1).max(0) as usize };
    if index >= MAX_WCS {
        return true;
    }
    let wpos = r.mcs_to_wcs(mpos);
    for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
        if let Some(word) = gc.arg(letter) {
            let v = r.to_mm(word);
            let offset = &mut r.wcs_offsets[index][i];
            if l == 2 {
                *offset = if r.absolute { v } else { *offset + v };
            } else {
                *offset -= v - wpos[i];
            }
        }
    }
    true
}

async fn g43(ctx: &Ctx, gc: &Gcode) -> Handled {
    let deltas = ctx.with(|b| {
        let r = &mut b.robot;
        let mut deltas = [0.0f32; 3];
        for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if let Some(word) = gc.arg(letter) {
                let v = r.to_mm(word);
                match gc.subcode {
                    1 => r.tool_offset[i] = v,
                    2 => {
                        r.tool_offset[i] += v;
                        deltas[i] = v;
                    }
                    _ => {}
                }
            }
        }
        deltas
    });
    if gc.subcode == 2 && deltas.iter().any(|d| *d != 0.0) {
        let rate = ctx.with(|b| f64::from(b.robot.seek_rate / 60.0));
        let xyz = deltas.map(|d| Some(f64::from(d)));
        return machine_move(ctx, xyz, rate, true, true).await;
    }
    Ok(true)
}

fn g92(b: &mut Board, gc: &Gcode) {
    match gc.subcode {
        1 | 2 => b.robot.g92 = [0.0; 3],
        0 if gc.args.is_empty() => b.robot.g92 = [0.0; 3],
        3 => {
            b.robot.g92 =
                [gc.arg('X').unwrap_or(0.0), gc.arg('Y').unwrap_or(0.0), gc.arg('Z').unwrap_or(0.0)];
        }
        4 => {
            let values: Vec<(usize, f64)> = ['X', 'Y', 'Z']
                .iter()
                .enumerate()
                .filter_map(|(i, l)| gc.arg(*l).map(|v| (i, f64::from(v))))
                .collect();
            b.motion.reset_axis_position(&values);
        }
        _ => {
            let wpos = b.robot.mcs_to_wcs(b.machine_xyz());
            for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                if let Some(word) = gc.arg(letter) {
                    b.robot.g92[i] += b.robot.to_mm(word) - wpos[i];
                }
            }
        }
    }
    if gc.subcode != 0 {
        return;
    }
    let mut resets = Vec::new();
    let active = modules::active_extruder(b);
    if gc.has('E') || gc.args.is_empty() {
        if let Some(e) = active {
            resets.push((e, f64::from(gc.arg('E').unwrap_or(0.0))));
        }
    }
    for i in 3..b.motion.axis_count() {
        if Some(i) == active {
            continue;
        }
        if let Some(v) = gc.arg(char::from(b'A' + (i - 3) as u8)) {
            resets.push((i, f64::from(v)));
        }
    }
    if !resets.is_empty() {
        b.motion.reset_axis_position(&resets);
    }
}

async fn g28_g30(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    let (grbl, nist) = ctx.with(|b| (b.grbl, b.robot.nist_g30));
    if gc.code == 30 && (!grbl || !nist || gc.has('P')) {
        return Ok(false);
    }
    match gc.subcode {
        0 if grbl => park(ctx, gc, reply).await,
        1 => {
            ctx.with(|b| save_position(b, gc, reply));
            Ok(true)
        }
        2 if gc.code == 28 && !grbl => park(ctx, gc, reply).await,
        _ => Ok(false),
    }
}

fn save_position(b: &mut Board, gc: &Gcode, reply: &mut Reply) {
    let homed = modules::is_homed(b);
    let can_z = modules::can_z_home(b);
    let current = b.machine_xyz();
    let pos = if gc.code == 28 { &mut b.robot.park } else { &mut b.robot.saved_position };
    if gc.args.is_empty() {
        if homed {
            *pos = current;
            if !can_z {
                pos[2] = f32::NAN;
            }
            reply.print("position saved, use M500 to make permanent\n");
        } else {
            reply.print("error:Cannot set predefined position unless axis are homed\n");
        }
        return;
    }
    let Some(x) = gc.arg('X') else {
        reply.print("error:Must supply X\n");
        return;
    };
    pos[0] = x;
    let Some(y) = gc.arg('Y') else {
        reply.print("error:Must supply Y\n");
        return;
    };
    pos[1] = y;
    if let Some(z) = gc.arg('Z') {
        if can_z {
            pos[2] = z;
        } else {
            reply.print("warning:cannot save Z as the z axis cannot be homed\n");
            pos[2] = f32::NAN;
        }
    }
}

async fn park(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    if !ctx.with(|b| modules::is_homed(b)) {
        reply.print("error:cannot move to predefined position as axis are not homed and MCS is unknown\n");
        return Ok(true);
    }
    let pos = ctx.with(|b| if gc.code == 28 { b.robot.park } else { b.robot.saved_position });
    if gc.code == 30 && (pos[0].is_nan() || pos[1].is_nan()) {
        reply.print(
            "error:cannot move to predefined position as it is not defined (Use G30.1 to define it)\n",
        );
        return Ok(true);
    }
    let (deltas, seek) = ctx.with(|b| {
        let r = &b.robot;
        let d = ['X', 'Y', 'Z'].map(|l| r.to_mm(gc.arg(l).unwrap_or(0.0)));
        (d, r.seek_rate)
    });
    if deltas.iter().any(|d| *d != 0.0) {
        machine_move(ctx, deltas.map(|d| Some(f64::from(d))), f64::from(seek / 60.0), true, true).await?;
    }
    let spm = ctx.with(|b| if b.robot.compliant_seek { 60.0 } else { b.robot.seconds_per_minute });
    let rate = f64::from(seek / spm);
    if !pos[2].is_nan() {
        machine_move(ctx, [None, None, Some(f64::from(pos[2]))], rate, false, true).await?;
    }
    machine_move(ctx, [Some(f64::from(pos[0])), Some(f64::from(pos[1])), None], rate, false, true).await
}
