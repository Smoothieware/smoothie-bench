//! Z probe (`ZProbe.cpp`): `[zprobe]` configuration, G30 (also the grbl form when `nist_G30` is off or P is
//! given), G38.2-G38.5, M48, M119 probe line, M670, M500. Leveling and calibration strategies (G29, G31, G32)
//! are not emulated and are reported as unsupported.
//!
//! Each probe move uses the exact-mode bench handshake (a Probe record with the feed, the ProbeReady
//! acknowledgement, disarm afterwards). Contact is detected like `read_probe`: a 1 kHz poll on the simulated
//! time grid while the axes move, with the `debounce_ms` counter; on contact every actuator stops at once.
use super::endstops::bench::{self, Kind};
use super::Handled;
use crate::cfg::{self, Cfg};
use crate::engine::dispatch::dispatch_gcode;
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply, Sink, Source, UNSUPPORTED};
use crate::gcode::{CommandLetter, Gcode};
use crate::motion::LineRequest;
use crate::pins::PinSpec;
use crate::robot::TagInfo;
use smallvec::smallvec;

#[cfg(test)]
mod tests;

/// `read_probe` period, µs (FastTicker at 1 kHz).
const POLL_US: u64 = 1_000;

/// Z probe state.
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware's ZProbe fields")]
pub struct ZProbe {
    /// Probe pin with its current inversion (M670 I and G38.4/G38.5 toggle it).
    pin: PinSpec,
    invert_override: bool,
    debounce_ms: f32,
    probe_height: f32,
    slow_feedrate: f32,
    fast_feedrate: f32,
    return_feedrate: f32,
    reverse_z: bool,
    max_travel: f32,
    dwell_before_probing: f32,
    /// A leveling or calibration strategy is configured (not emulated).
    leveling: bool,
    calibration: bool,
}

impl ZProbe {
    /// `None` when disabled.
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        log.push("DEBUG: configure zprobe\n".to_owned());
        let probe = Self::from_config(cfg, io, log);
        if probe.is_none() {
            log.push("INFO: No ZProbe configured\n".to_owned());
        }
        probe
    }

    fn from_config(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        if !cfg.has_section("zprobe") {
            log.push("INFO: config-zprobe: no zprobe section found\n".to_owned());
            return None;
        }
        let keys = cfg.section("zprobe");
        if !cfg::boolean(&keys, "enable", false) {
            return None;
        }
        let Some(pin) = PinSpec::parse(&cfg::string(&keys, "probe_pin", "nc")) else {
            log.push("ERROR: config-zprobe: no pin or illegal pin\n".to_owned());
            return None;
        };
        io.pins.add_input(&pin);
        log.push(format!("INFO: config-zprobe: Probe pin: {}\n", pin.host_name()));
        let strategy = |key: &str, known: &[&str], log: &mut Vec<String>| {
            let name = cfg::string(&keys, key, "");
            if name.is_empty() {
                return false;
            }
            if known.contains(&name.as_str()) {
                log.push(format!(
                    "WARNING: {UNSUPPORTED}: zprobe {key} strategy {name} is not emulated in fast mode\n"
                ));
            } else {
                log.push(format!("ERROR: config-zprobe: Unknown {key} stratagy: {name}"));
            }
            true
        };
        let leveling = strategy("leveling", &["three point", "delta grid", "cartesian grid"], log);
        let calibration = strategy("calibration", &["delta"], log);
        Some(Self {
            pin,
            invert_override: false,
            debounce_ms: cfg::float(&keys, "debounce_ms", 0.0),
            probe_height: cfg::float(&keys, "probe_height", 5.0),
            slow_feedrate: cfg::float(&keys, "slow_feedrate", 5.0),
            fast_feedrate: cfg::float(&keys, "fast_feedrate", 100.0),
            return_feedrate: cfg::float(&keys, "return_feedrate", 0.0),
            reverse_z: cfg::boolean(&keys, "reverse_z", false),
            max_travel: cfg::float(&keys, "max_travel", 200.0),
            dwell_before_probing: cfg::float(&keys, "dwell_before_probing", 0.0),
            leveling,
            calibration,
        })
    }
}

/// Runs `f` on the probe (taken out meanwhile); `None` without the module.
fn with_zp<R>(ctx: &Ctx, f: impl FnOnce(&mut ZProbe, &mut Board) -> R) -> Option<R> {
    ctx.with(|b| {
        let mut zp = b.modules.zprobe.take()?;
        let result = f(&mut zp, b);
        b.modules.zprobe = Some(zp);
        Some(result)
    })
}

fn triggered(ctx: &Ctx) -> bool {
    with_zp(ctx, |zp, b| b.io.pins.get(&zp.pin)).unwrap_or(false)
}

/// G-code handler.
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    if ctx.with(|b| b.modules.zprobe.is_none()) {
        return Ok(false);
    }
    match (gc.letter, gc.code) {
        (CommandLetter::G, 29..=32) => g29_g32(ctx, gc, reply).await,
        (CommandLetter::G, 38) => Ok(g38(ctx, gc, reply).await),
        (CommandLetter::M, 48) => {
            m48(ctx, gc, reply).await;
            Ok(true)
        }
        (CommandLetter::M, 119 | 670 | 500) => {
            Ok(with_zp(ctx, |zp, _| mcode(zp, gc, reply)).unwrap_or(false))
        }
        _ => Ok(false),
    }
}

fn mcode(zp: &mut ZProbe, gc: &Gcode, reply: &mut Reply) -> bool {
    match gc.code {
        119 => {
            reply.print(format!(" (Probe){} ", zp.pin.host_name()));
            reply.append_nl = true;
        }
        670 => {
            let set = |v: &mut f32, c: char| {
                if let Some(a) = gc.arg(c) {
                    *v = a;
                }
            };
            set(&mut zp.slow_feedrate, 'S');
            set(&mut zp.fast_feedrate, 'K');
            set(&mut zp.return_feedrate, 'R');
            set(&mut zp.max_travel, 'Z');
            set(&mut zp.probe_height, 'H');
            if let Some(i) = gc.arg('I') {
                zp.invert_override = i != 0.0;
                zp.pin.inverted ^= zp.invert_override;
            }
            set(&mut zp.dwell_before_probing, 'D');
        }
        _ => {
            let v = [
                zp.slow_feedrate,
                zp.fast_feedrate,
                zp.return_feedrate,
                zp.max_travel,
                zp.probe_height,
                zp.dwell_before_probing,
            ]
            .map(f64::from);
            reply.print(format!(
                ";Probe feedrates Slow/fast(K)/Return (mm/sec) max_travel (mm) height (mm) dwell (s):\n\
                 M670 S{:.2} K{:.2} R{:.2} Z{:.2} H{:.2} D{:.2}\n",
                v[0], v[1], v[2], v[3], v[4], v[5]
            ));
        }
    }
    true
}

async fn g29_g32(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    let (grbl, nist) = ctx.with(|b| (b.grbl, b.robot.nist_g30));
    if gc.code == 30 && grbl && nist && !gc.has('P') {
        return Ok(false);
    }
    ctx.wait_idle().await;
    if triggered(ctx) {
        reply.print("ZProbe triggered before move, aborting command.\n");
        return Ok(true);
    }
    if gc.code == 30 {
        return g30(ctx, gc, reply).await;
    }
    let (leveling, calibration) =
        with_zp(ctx, |zp, _| (zp.leveling, zp.calibration)).unwrap_or((false, false));
    let unsupported = |ctx: &Ctx, reply: &mut Reply| {
        let what = format!("G{} with a zprobe strategy", gc.code);
        reply.print(format!("WARNING: {UNSUPPORTED}: {what} is not emulated in fast mode\n"));
        ctx.with(|b| b.unsupported(&what));
    };
    match gc.arg('P') {
        None if leveling || calibration => unsupported(ctx, reply),
        None => reply.print(format!("No strategy found to handle G{}\n", gc.code)),
        Some(p) => {
            let p = p as u16;
            if p > 1 {
                reply.print("Only P0 and P1 supported\n");
            } else if (p == 0 && leveling) || (p == 1 && calibration) {
                unsupported(ctx, reply);
            } else {
                reply.print(format!("strategy #{p} did not handle G{}\n", gc.code));
            }
        }
    }
    Ok(false)
}

async fn g30(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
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
            let g92 = Gcode { letter: CommandLetter::G, code: 92, subcode: 0, args: smallvec![('Z', z)] };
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
async fn run_probe(ctx: &Ctx, feedrate: f32, max_dist: Option<f32>, reverse: bool) -> (bool, f32) {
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
async fn run_probe_return(ctx: &Ctx, feedrate: f32, max_dist: Option<f32>, reverse: bool) -> (bool, f32) {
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
    move_z_absolute(ctx, save_z, fr).await;
    result
}

/// `move_z(z, feedrate, false)`: G1 Z in machine coordinates through the dispatcher (null stream).
async fn move_z_absolute(ctx: &Ctx, z: f32, feedrate: f32) {
    ctx.with(|b| {
        b.robot.push_state();
        b.robot.absolute = true;
        b.robot.next_mcs = true;
    });
    let gc = Gcode {
        letter: CommandLetter::G,
        code: 1,
        subcode: 0,
        args: smallvec![('Z', z), ('F', feedrate * 60.0)],
    };
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch_gcode(ctx, Source::Internal, &gc, &mut null, true)).await;
    ctx.wait_idle().await;
    ctx.with(|b| b.robot.pop_state());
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
async fn g38(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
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
    probe_xyz(ctx, gc, reply).await;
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
    let homed_ok = ctx.with(|b| !b.robot.must_be_homed || super::is_homed(b));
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
async fn m48(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) {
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
