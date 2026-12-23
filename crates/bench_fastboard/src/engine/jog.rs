//! `$J [-c] [-r] X.. Y.. Z.. A.. B.. C.. E.. [S<scale>|F<mm/min>]` (`CommandShell::jog_cmd`).
//!
//! The continuous mode (`-c`) keeps up to three blocks of length `d` queued until the console sends ^Y, then lets
//! the queued blocks finish (the firmware lets its last block decelerate). The stop distance can therefore be up
//! to three blocks instead of one; the reply (`ok` after the stop) is the firmware's.
use super::config_set::shift_parameter;
use super::{Ctx, Reply, Source};
use crate::modules;
use crate::motion::LineRequest;
use crate::robot::TagInfo;

/// Runs `$J`; always `true` (handled).
pub async fn run(ctx: &Ctx, source: Source, args: &str, reply: &mut Reply) -> bool {
    if args.is_empty() {
        reply.print("usage: $J [-c] [-r] X0.01 [Y1] [Z1] [S0.5|Fnnn] - axis can be XYZABCE, optional speed is scale of max_rate or specify Feedrate. -c turns on continuous jog mode\n");
        return true;
    }
    ctx.with(|b| b.robot.push_state());
    jog(ctx, source, args, reply).await;
    ctx.with(|b| b.robot.pop_state());
    true
}

async fn jog(ctx: &Ctx, source: Source, args: &str, reply: &mut Reply) {
    reply.no_response = true;
    let n = ctx.with(|b| b.motion.axis_count());
    let mut delta: Vec<Option<f64>> = vec![None; n];
    let (mut scale, mut fr, mut cont) = (1.0f32, f32::NAN, false);
    let mut params = args.to_owned();
    while !params.is_empty() {
        let p = shift_parameter(&mut params);
        if p.is_empty() {
            break;
        }
        let bytes = p.as_bytes();
        if bytes.len() == 2 && bytes[0] == b'-' {
            match bytes[1].to_ascii_uppercase() {
                b'C' => cont = true,
                b'R' => reply.no_response = false,
                other => {
                    reply.print(format!("error:illegal option {}\n", char::from(other)));
                    return;
                }
            }
            continue;
        }
        let mut ax = char::from(bytes[0]).to_ascii_uppercase();
        let value = crate::cfg::strtof(&p[1..]);
        match ax {
            'S' => {
                scale = value;
                fr = f32::NAN;
                continue;
            }
            'F' => {
                scale = 1.0;
                fr = value / 60.0;
                continue;
            }
            ';' => break,
            'E' => {
                if let Some(e) = ctx.with(|b| modules::active_extruder(b)) {
                    ax = char::from(b'A' + (e - 3) as u8);
                }
            }
            _ => {}
        }
        if !matches!(ax, 'X'..='Z' | 'A'..='C') {
            reply.print(format!("error:bad axis {ax}\n"));
            return;
        }
        let a = if ax >= 'X' { (ax as u8 - b'X') as usize } else { (ax as u8 - b'A') as usize + 3 };
        if a >= n {
            reply.print(format!("error:axis out of range {ax}\n"));
            return;
        }
        delta[a] = Some(f64::from(value));
    }
    let report = ctx.with(|b| b.motion.settings_report());
    let rate = delta
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_some())
        .map(|(i, _)| report.actuator_max_rate[i])
        .fold(f64::NAN, f64::min);
    if delta.iter().all(Option::is_none) {
        reply.print("error:no delta jog specified\n");
        return;
    }
    let (halted, grbl, must, homed) =
        ctx.with(|b| (b.halted, b.grbl, b.robot.must_be_homed, modules::is_homed(b)));
    if halted {
        reply.print(if grbl { "error:Alarm lock\n" } else { "!!\n" });
        return;
    }
    if must && !homed {
        ctx.with(super::Board::halt);
        reply.print("Error: Must be homed before moving\n");
        return;
    }
    let mut fr = if fr.is_nan() { rate * f64::from(scale) } else { f64::from(fr).min(rate) };
    if !cont {
        queue_delta(ctx, &delta, fr);
        ctx.with(|b| b.motion.force_start());
        return;
    }
    reply.no_response = false;
    let Source::Console(id) = source else { return };
    if take_stop(ctx, id) {
        return;
    }
    let mut acc = report.acceleration;
    for (i, d) in delta.iter().enumerate() {
        if let (Some(_), Some(a)) = (d, report.actuator_acceleration[i]) {
            if a > 0.0001 && a < acc {
                acc = a;
            }
        }
    }
    let d = (fr * fr / (2.0 * acc)).max(0.3333);
    if d * 3.0 / fr > 5.0 {
        fr = (d * 3.0 / 5.0).min(rate);
    }
    let step: Vec<Option<f64>> = delta.iter().map(|v| v.map(|v| if v < 0.0 { -d } else { d })).collect();
    ctx.wait_idle().await;
    // Turn off any compensation transform so Z does not move as we jog (restored at the end).
    let savect = ctx.with(crate::modules::zprobe::save_and_reset_compensation);
    ctx.with(|b| b.continuous_jog = true);
    loop {
        let stop = ctx.with(|b| b.halted || b.consoles.get(&id).is_none_or(|c| c.stop_request));
        if stop {
            break;
        }
        while ctx.with(|b| b.motion.queued_blocks() < 3) {
            queue_delta(ctx, &step, fr);
        }
        ctx.with(|b| b.motion.force_start());
        ctx.wait_until(|b| {
            b.halted || b.motion.queued_blocks() < 3 || b.consoles.get(&id).is_none_or(|c| c.stop_request)
        })
        .await;
    }
    ctx.with(|b| b.continuous_jog = false);
    take_stop(ctx, id);
    ctx.wait_idle().await;
    ctx.with(|b| b.motion.set_compensation(savect));
}

fn take_stop(ctx: &Ctx, id: crate::net::ConsoleId) -> bool {
    ctx.with(|b| b.consoles.get_mut(&id).is_some_and(|c| std::mem::take(&mut c.stop_request)))
}

/// `delta_move`: relative machine move of the given axes, no segmentation.
fn queue_delta(ctx: &Ctx, delta: &[Option<f64>], rate: f64) {
    ctx.with(|b| {
        let mut target = b.motion.milestone().to_vec();
        for (i, d) in delta.iter().enumerate() {
            if let Some(d) = d {
                target[i] += d;
            }
        }
        let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek: true });
        let _ = b.motion.append_line(&LineRequest {
            target,
            rate_mm_s: rate,
            seek: true,
            no_segmentation: true,
            tag,
        });
    });
}
