//! Probe moves and the probe G/M-codes (`ZProbe::run_probe`, `run_probe_return`, `doProbeAt`, `move_xy`,
//! `move_z`, `home`, G30, G38.x, M48) shared by the strategies.
use super::{triggered, with_zp};
use crate::engine::dispatch::dispatch_gcode;
use crate::engine::{Board, Ctx, Reply, Sink, Source};
use crate::gcode::{CommandLetter, Gcode};
use crate::modules::endstops::bench::{self, Kind};
use crate::modules::Handled;
use crate::motion::LineRequest;
use crate::robot::TagInfo;
use smallvec::{smallvec, SmallVec};

/// `read_probe` period, µs (FastTicker at 1 kHz).
const POLL_US: u64 = 1_000;

pub(super) async fn g30(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    if gc.subcode != 0 {
        return Ok(false);
    }
    let set_z = gc.arg('Z');
    let reverse = gc.arg('R').is_some_and(|r| r != 0.0);
    let rate = match gc.arg('F') {
        Some(f) => f / 60.0,
        None => with_zp(ctx, |zp, _| zp.slow_feedrate).unwrap_or(0.0),
    };
    let (ok, mm) = if set_z.is_some() || gc.has('L') {
        run_probe(ctx, rate, None, reverse).await
    } else {
        run_probe_return(ctx, rate, None, reverse).await
    };
    if ok {
        reply.print(format!("Z:{:.4}\n", f64::from(mm)));
        if let Some(z) = set_z {
            let g92 = Gcode {
                letter: CommandLetter::G,
                code: 92,
                subcode: 0,
                args: smallvec![('Z', z)],
                tool_word: false,
            };
            Box::pin(dispatch_gcode(ctx, Source::Internal, &g92, reply, true)).await;
        }
    } else {
        reply.print("ZProbe not triggered\n");
    }
    Ok(true)
}

/// Queues a relative probe move of X Y Z (`None`: axis not moved) at `rate_mm_s` as a single unsegmented block
/// and watches the probe until the motion is idle; `true` when the probe triggered.
async fn probe_move(ctx: &Ctx, delta: [Option<f64>; 3], rate_mm_s: f64, seek: bool) -> bool {
    let Some((pin, debounce_ms)) = with_zp(ctx, |zp, _| (zp.pin, zp.debounce_ms)) else { return false };
    let cycle =
        bench::arm(ctx, Kind::Probe { pin: pin.index, feed_um_s: bench::feed_um_s(rate_mm_s as f32) }).await;
    let mut detected = false;
    if cycle.ready && rate_mm_s > 0.0 {
        let queued = ctx.with(|b| {
            let mut target = b.motion.milestone().to_vec();
            for (t, d) in target.iter_mut().zip(delta) {
                *t += d.unwrap_or(0.0);
            }
            let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek });
            let request = LineRequest { target, rate_mm_s, seek, no_segmentation: true, tag };
            let result = b.motion.append_line(&request);
            b.motion.force_start();
            result
        });
        if queued.is_err() {
            // The firmware's G1 error goes to a null stream, then the dispatcher halts.
            ctx.with(Board::halt);
        }
        let mut debounce = 0.0f32;
        loop {
            let next = ctx.with(|b| bench::next_tick(b.io.now_us, POLL_US));
            bench::wait_until_or(ctx, next, |b| b.halted || b.motion.is_idle()).await;
            if ctx.with(|b| b.halted || b.motion.is_idle()) {
                break;
            }
            if detected {
                continue;
            }
            ctx.with(|b| {
                if b.io.pins.get(&pin) {
                    if debounce < debounce_ms {
                        debounce += 1.0;
                    } else {
                        b.motion.stop_actuators(u8::MAX);
                        detected = true;
                    }
                } else {
                    debounce = 0.0;
                }
            });
        }
    }
    ctx.with(|b| bench::disarm(b, &cycle));
    detected
}

/// `run_probe`: Z move until contact (at most `max_dist`, default `max_travel`); `(detected, mm moved)`.
pub(super) async fn run_probe(ctx: &Ctx, feedrate: f32, max_dist: Option<f32>, reverse: bool) -> (bool, f32) {
    let Some((pressed, maxz, dwell, down)) = with_zp(ctx, |zp, b| {
        // `(!reverse_z) XOR reverse`: probe downwards.
        let down = zp.reverse_z == reverse;
        (b.io.pins.get(&zp.pin), max_dist.unwrap_or(zp.max_travel), zp.dwell_before_probing, down)
    }) else {
        return (false, 0.0);
    };
    if pressed {
        return (false, 0.0);
    }
    let z_start = ctx.with(|b| b.motion.executed_actuator_position()[2] as f32);
    if dwell > 0.0001 {
        ctx.sleep_us((f64::from(dwell) * 1_000_000.0) as u64, false).await;
    }
    let dz = f64::from(if down { -maxz } else { maxz });
    // `delta_move`: a G0 in machine coordinates without segmentation.
    let detected = probe_move(ctx, [None, None, Some(dz)], f64::from(feedrate), true).await;
    ctx.with(|b| {
        if b.halted {
            return (false, 0.0);
        }
        let mm = z_start - b.motion.executed_actuator_position()[2] as f32;
        b.robot.last_probe = ([0.0, 0.0, mm], detected);
        if detected {
            // reset_position_from_current_actuator_position
            b.motion.stop_now();
        }
        (detected, mm)
    })
}

/// `run_probe_return`: probe, then go back to the starting Z.
pub(super) async fn run_probe_return(
    ctx: &Ctx,
    feedrate: f32,
    max_dist: Option<f32>,
    reverse: bool,
) -> (bool, f32) {
    let save_z = ctx.with(|b| b.machine_xyz()[2]);
    let result = run_probe(ctx, feedrate, max_dist, reverse).await;
    let fr = with_zp(ctx, |zp, _| {
        if zp.return_feedrate == 0.0 {
            (zp.slow_feedrate * 2.0).min(zp.fast_feedrate)
        } else {
            zp.return_feedrate
        }
    })
    .unwrap_or(0.0);
    move_z(ctx, save_z, fr, false).await;
    result
}

/// `move_xy` / `move_x` / `move_z`: G1 through the dispatcher (null stream) under push/pop state, absolute in
/// machine coordinates or relative, then wait for idle.
async fn move_axes(ctx: &Ctx, words: SmallVec<[(char, f32); 8]>, relative: bool) {
    ctx.with(|b| {
        b.robot.push_state();
        if relative {
            b.robot.absolute = false;
        } else {
            b.robot.absolute = true;
            b.robot.next_mcs = true;
        }
    });
    let gc = Gcode { letter: CommandLetter::G, code: 1, subcode: 0, args: words, tool_word: false };
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch_gcode(ctx, Source::Internal, &gc, &mut null, true)).await;
    ctx.wait_idle().await;
    ctx.with(|b| b.robot.pop_state());
}

/// `ZProbe::move_z(z, feedrate, relative)`.
pub(super) async fn move_z(ctx: &Ctx, z: f32, feedrate: f32, relative: bool) {
    move_axes(ctx, smallvec![('Z', z), ('F', feedrate * 60.0)], relative).await;
}

/// `ZProbe::move_xy(x, y, feedrate, relative)`.
pub(super) async fn move_xy(ctx: &Ctx, x: f32, y: f32, feedrate: f32, relative: bool) {
    move_axes(ctx, smallvec![('X', x), ('Y', y), ('F', feedrate * 60.0)], relative).await;
}

/// `ZProbe::home()`: `G28` (`G28.2` in grbl mode) through the dispatcher, null stream.
pub(super) async fn home(ctx: &Ctx) {
    let grbl = ctx.with(|b| b.grbl);
    let gc = Gcode {
        letter: CommandLetter::G,
        code: 28,
        subcode: if grbl { 2 } else { 0 },
        args: smallvec![],
        tool_word: false,
    };
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch_gcode(ctx, Source::Internal, &gc, &mut null, true)).await;
}

/// `ThreePointStrategy::homeXY()`: `G28 X0 Y0` sent through the varargs dispatch, where the 0 subcode ends the
/// words in Smoothie mode (a plain `G28`) and grbl mode sends `G28.2 X0 Y0`.
pub(super) async fn home_xy(ctx: &Ctx) {
    let grbl = ctx.with(|b| b.grbl);
    let gc = if grbl {
        Gcode {
            letter: CommandLetter::G,
            code: 28,
            subcode: 2,
            args: smallvec![('X', 0.0), ('Y', 0.0)],
            tool_word: false,
        }
    } else {
        Gcode { letter: CommandLetter::G, code: 28, subcode: 0, args: smallvec![], tool_word: false }
    };
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch_gcode(ctx, Source::Internal, &gc, &mut null, true)).await;
}

/// `ZProbe::doProbeAt`: move to X Y at the fast feed rate, then `run_probe_return` at the slow rate;
/// `(detected, mm)`.
pub(super) async fn do_probe_at(ctx: &Ctx, x: f32, y: f32) -> (bool, f32) {
    let Some((fast, slow)) = with_zp(ctx, |zp, _| (zp.fast_feedrate, zp.slow_feedrate)) else {
        return (false, 0.0);
    };
    move_xy(ctx, x, y, fast, false).await;
    if ctx.with(|b| b.halted) {
        return (false, 0.0);
    }
    run_probe_return(ctx, slow, None, false).await
}

/// Runs one G-code line through the dispatcher on a null stream (`before_probe_gcode`, `after_probe_gcode`).
pub(super) async fn dispatch_null(ctx: &Ctx, line: &str) {
    let mut null = Reply::new(Sink::Null);
    Box::pin(crate::engine::dispatch::dispatch_line(ctx, Source::Internal, line, &mut null)).await;
}

/// Toggles the probe inversion as G38.4 / G38.5 do (before and after the probe).
fn toggle_inversion(ctx: &Ctx, before: bool) {
    with_zp(ctx, |zp, _| {
        if before {
            zp.invert_override = !zp.invert_override;
            zp.pin.inverted ^= zp.invert_override;
        } else {
            zp.pin.inverted ^= zp.invert_override;
            zp.invert_override = !zp.invert_override;
        }
    });
}

/// G38.2-G38.5; returns whether the code was handled.
pub(super) async fn g38(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
    if !(2..=5).contains(&gc.subcode) {
        reply.print("error:Only G38.2 to G38.5 are supported\n");
        return false;
    }
    let invert = gc.subcode >= 4;
    if invert {
        toggle_inversion(ctx, true);
    }
    let mask = u8::from(gc.has('X')) | u8::from(gc.has('Y')) << 1 | u8::from(gc.has('Z')) << 2;
    if mask == 0 {
        reply.print("error:at least one of X Y or Z must be specified\n");
        return true;
    }
    if mask > 4 {
        reply.print("error:Z cannot be probed at the same time as X or Y\n");
        return true;
    }
    // Turn off any compensation transform so Z does not move as X Y move (no reset move).
    let savect = ctx.with(|b| b.motion.take_compensation());
    probe_xyz(ctx, gc, reply).await;
    ctx.with(|b| b.motion.set_compensation(savect));
    if invert {
        toggle_inversion(ctx, false);
    }
    true
}

/// `probe_XYZ`: relative G1 (no segmentation) until contact, `[PRB:...]`, `ALARM: Probe fail` for G38.2/.4.
async fn probe_xyz(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) {
    ctx.wait_idle().await;
    if triggered(ctx) {
        reply.print("error:ZProbe triggered before move, aborting command.\n");
        return;
    }
    let rate = match gc.arg('F') {
        Some(f) => f / 60.0,
        None => with_zp(ctx, |zp, _| zp.slow_feedrate).unwrap_or(0.0),
    };
    // The firmware dispatches `G1 <axis> F<rate*60>` relative under push/pop state: the homed gate, the unit
    // conversion and the feed override apply.
    let homed_ok = ctx.with(|b| !b.robot.must_be_homed || crate::modules::is_homed(b));
    let detected = if homed_ok {
        let (delta, rate_mm_s) = ctx.with(|b| {
            let r = &b.robot;
            let delta = ['X', 'Y', 'Z'].map(|c| gc.arg(c).map(|v| f64::from(r.to_mm(v))));
            (delta, f64::from(r.to_mm(rate * 60.0) / r.seconds_per_minute))
        });
        probe_move(ctx, delta, rate_mm_s, false).await
    } else {
        ctx.with(Board::halt);
        false
    };
    if ctx.with(|b| b.halted) {
        return;
    }
    let pos = ctx.with(|b| {
        b.motion.stop_now();
        let pos = b.machine_xyz();
        b.robot.last_probe = (pos, detected);
        pos
    });
    let p = pos.map(f64::from);
    reply.print(format!("[PRB:{:.3},{:.3},{:.3}:{}]\n", p[0], p[1], p[2], u8::from(detected)));
    if !detected && (gc.subcode == 2 || gc.subcode == 4) {
        reply.print("ALARM: Probe fail\n");
        ctx.with(Board::halt);
    }
}

/// M48: probe repeatability (`P` runs, 20 mm at most each).
pub(super) async fn m48(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) {
    let n = gc.arg('P').map_or(10, |p| p as i32);
    let rate = match gc.arg('F') {
        Some(f) => f / 60.0,
        None => with_zp(ctx, |zp, _| zp.slow_feedrate).unwrap_or(0.0),
    };
    let (mut maxz, mut minz) = (-1e6f32, 1e6f32);
    for _ in 0..n {
        let (ok, mm) = run_probe_return(ctx, rate, Some(20.0), false).await;
        if ctx.with(|b| b.halted) {
            break;
        }
        if ok {
            reply.print(format!("Z:{:.4}\n", f64::from(mm)));
            minz = minz.min(mm);
            maxz = maxz.max(mm);
        } else {
            reply.print("ZProbe not triggered, place probe less than 20mm from bed\n");
            break;
        }
    }
    reply.print(format!("Delta: {:.4}\n", f64::from((maxz - minz).abs())));
}
