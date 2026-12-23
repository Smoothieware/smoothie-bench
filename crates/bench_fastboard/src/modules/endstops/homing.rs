//! The homing cycle (`process_home_command`, `home`, `home_xy`, `back_off_home`, `move_to_origin`) with the
//! staged firmware's bench handshake around every homing move (`bench_homing_move`).
//!
//! Endstop detection follows `read_endstops`: a 100 Hz poll on the simulated-time grid, active only during the
//! fast and slow approaches, with the `debounce_ms` counter, stopping the actuator(s) of a triggered endstop.
use super::bench::{self, Kind};
use super::{with_es, Endstops, Status};
use crate::channel::HomingArm;
use crate::engine::dispatch::dispatch_gcode;
use crate::engine::{Board, Ctx, Reply, Sink, Source};
use crate::gcode::{CommandLetter, Gcode};
use crate::modules::zprobe;
use crate::motion::LineRequest;
use crate::robot::TagInfo;
use smallvec::smallvec;

/// `read_endstops` period, µs (SlowTicker at 100 Hz).
const POLL_US: u64 = 10_000;

/// Bit set of axes / actuators (bit i = axis i).
pub(super) type Axes = u8;

fn bit(i: usize) -> Axes {
    1 << i
}

fn has(axes: Axes, i: usize) -> bool {
    axes & bit(i) != 0
}

/// Actuators a homing move drives: the per-actuator `is_moving` the firmware polls.
fn moving_actuators(es: &Endstops, b: &Board, delta: &[f32]) -> u8 {
    let d = |i: usize| delta.get(i).is_some_and(|v| *v != 0.0);
    let mut mask = 0;
    if b.motion.is_delta() || es.common.delta || es.common.rdelta {
        if d(0) || d(1) || d(2) {
            mask |= 0b111;
        }
    } else if es.common.corexy {
        if d(0) || d(1) {
            mask |= 0b011;
        }
        if d(2) {
            mask |= 0b100;
        }
    } else {
        mask |= (0..3).filter(|i| d(*i)).fold(0, |m, i| m | bit(i));
    }
    (3..delta.len().min(8)).filter(|i| d(*i)).fold(mask, |m, i| m | bit(i))
}

/// One `read_endstops` pass. `moving` = actuators still driven by the current move.
fn read_endstops(es: &mut Endstops, b: &mut Board, moving: &mut u8) {
    if !matches!(es.status, Status::Fast | Status::Slow) || b.motion.is_idle() {
        return;
    }
    let corexy = es.common.corexy;
    let debounce_ms = es.common.debounce_ms;
    let mut stop = 0u8;
    for h in &es.homing {
        let Some(p) = h.pin_info else { continue };
        let m = h.axis_index;
        if corexy && m < 2 && !has(es.axis_to_home, m) {
            continue;
        }
        if *moving & bit(m) == 0 {
            continue;
        }
        let e = &mut es.endstops[p];
        if b.io.pins.get(&e.pin) {
            if e.debounce < debounce_ms {
                e.debounce += 10.0;
            } else {
                stop |= if corexy && m < 2 { 0b011 } else { bit(m) };
                e.triggered = true;
            }
        } else {
            e.debounce = 0.0;
        }
    }
    if stop != 0 {
        *moving &= !stop;
        b.motion.stop_actuators(stop);
    }
}

/// `bench_homing_move`: arm, `delta_move` (a relative G0 without segmentation), wait for idle while polling
/// the endstops, disarm.
async fn homing_move(ctx: &Ctx, delta: &[f32], rate: f32, backing_off: bool) {
    let (arm, poll) = with_es(ctx, |es, b| {
        let n = b.motion.axis_count().min(8);
        let axes = (0..delta.len().min(n)).filter(|i| delta[*i] != 0.0).fold(0, |m, i| m | bit(i));
        let arm = HomingArm {
            feed_um_s: bench::feed_um_s(rate),
            axes,
            backing_off,
            debounce_polls: (f64::from(es.common.debounce_ms) / 10.0).ceil().max(0.0) as u32,
        };
        (arm, matches!(es.status, Status::Fast | Status::Slow))
    })
    .unwrap_or((HomingArm { feed_um_s: 0, axes: 0, backing_off, debounce_polls: 0 }, false));
    let cycle = bench::arm(ctx, Kind::Homing(arm)).await;
    if cycle.ready && rate > 0.0 {
        let mut moving = with_es(ctx, |es, b| {
            let mut target = b.motion.milestone().to_vec();
            for (t, d) in target.iter_mut().zip(delta) {
                *t += f64::from(*d);
            }
            let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek: true });
            let request =
                LineRequest { target, rate_mm_s: f64::from(rate), seek: true, no_segmentation: true, tag };
            let queued = b.motion.append_line(&request).unwrap_or(false);
            b.motion.force_start();
            if queued {
                moving_actuators(es, b, delta)
            } else {
                0
            }
        })
        .unwrap_or(0);
        loop {
            let next = ctx.with(|b| bench::next_tick(b.io.now_us, POLL_US));
            bench::wait_until_or(ctx, next, |b| b.halted || b.motion.is_idle()).await;
            if ctx.with(|b| b.halted || b.motion.is_idle()) {
                break;
            }
            if poll {
                with_es(ctx, |es, b| read_endstops(es, b, &mut moving));
            }
        }
    }
    ctx.with(|b| bench::disarm(b, &cycle));
}

fn signed(value: f32, negative: bool) -> f32 {
    if negative {
        -value
    } else {
        value
    }
}

async fn home_xy(ctx: &Ctx) {
    let plan = with_es(ctx, |es, _| {
        let (x, y) = (&es.homing[0], &es.homing[1]);
        let a = es.axis_to_home;
        if has(a, 0) && has(a, 1) {
            let delta =
                vec![signed(x.max_travel, x.home_direction), signed(y.max_travel, y.home_direction), 0.0];
            Some((delta, x.fast_rate.min(y.fast_rate)))
        } else if has(a, 0) {
            Some((vec![signed(x.max_travel, x.home_direction), 0.0, 0.0], x.fast_rate))
        } else if has(a, 1) {
            Some((vec![0.0, signed(y.max_travel, y.home_direction), 0.0], y.fast_rate))
        } else {
            None
        }
    })
    .flatten();
    if let Some((delta, rate)) = plan {
        homing_move(ctx, &delta, rate, false).await;
    }
}

/// Sets the status (and returns the homing axis list length).
fn set_status(ctx: &Ctx, status: Status) {
    with_es(ctx, |es, _| es.status = status);
}

/// `home(axes)`: fast approach, endstop check, retract, slow approach, position re-sync.
async fn home(ctx: &Ctx, axes: Axes) {
    let Some(home_z_first) = with_es(ctx, |es, b| {
        for e in &mut es.endstops {
            e.debounce = 0.0;
            e.triggered = false;
        }
        es.axis_to_home = axes;
        es.status = Status::Fast;
        if es.common.scara {
            // Polar bots home in actuator space.
            b.motion.set_arm_disabled(true);
        }
        es.common.home_z_first
    }) else {
        return;
    };
    if !home_z_first {
        home_xy(ctx).await;
    }
    if has(axes, 2) {
        let z = with_es(ctx, |es, _| {
            (signed(es.homing[2].max_travel, es.homing[2].home_direction), es.homing[2].fast_rate)
        });
        if let Some((d, rate)) = z {
            homing_move(ctx, &[0.0, 0.0, d], rate, false).await;
        }
    }
    if home_z_first {
        home_xy(ctx).await;
    }
    let count = with_es(ctx, |es, _| es.homing.len()).unwrap_or(0);
    for i in 3..count {
        if has(axes, i) {
            let Some((d, rate)) = with_es(ctx, |es, _| {
                (signed(es.homing[i].max_travel, es.homing[i].home_direction), es.homing[i].fast_rate)
            }) else {
                return;
            };
            let mut delta = vec![0.0; i + 1];
            delta[i] = d;
            homing_move(ctx, &delta, rate, false).await;
        }
    }
    let ok = with_es(ctx, |es, b| {
        if b.halted {
            es.status = Status::NotHoming;
            b.motion.set_arm_disabled(false);
            return false;
        }
        let triggered = |i: usize| es.homing[i].pin_info.is_some_and(|p| es.endstops[p].triggered);
        let xyz = axes & 0b111 != 0;
        let delta = es.common.delta || es.common.rdelta;
        let failed = (0..3).any(|i| xyz && (has(axes, i) || delta) && !triggered(i))
            || (3..es.homing.len()).any(|i| has(axes, i) && !triggered(i));
        if failed {
            es.status = Status::NotHoming;
            b.halt();
            b.motion.set_arm_disabled(false);
            return false;
        }
        if !es.common.scara {
            // reset_position_from_current_actuator_position (not for polar bots: they keep the axis-space
            // milestones until the end of the cycle)
            b.motion.stop_now();
        }
        true
    })
    .unwrap_or(false);
    if !ok {
        return;
    }
    // Retract away from the endstops, then approach slowly (twice the retract distance).
    let Some((back, toward, rate)) = with_es(ctx, |es, _| {
        es.status = Status::MovingBack;
        let n = es.homing.len();
        let mut back = vec![0.0; n];
        let mut toward = vec![0.0; n];
        let mut rate = 0.0f32;
        for h in &es.homing {
            let c = h.axis_index;
            if has(axes, c) {
                back[c] = signed(h.retract, !h.home_direction);
                toward[c] = signed(h.retract * 2.0, h.home_direction);
                rate = if rate == 0.0 { h.slow_rate } else { rate.min(h.slow_rate) };
            }
        }
        (back, toward, rate)
    }) else {
        return;
    };
    homing_move(ctx, &back, rate, true).await;
    set_status(ctx, Status::Slow);
    homing_move(ctx, &toward, rate, false).await;
    with_es(ctx, |es, b| {
        b.motion.stop_now();
        b.motion.set_arm_disabled(false);
        es.status = Status::NotHoming;
    });
}

impl Endstops {
    /// `request("set_trim")`: the delta endstop trims (Z-probe delta calibration).
    pub(in crate::modules) fn set_trim(&mut self, trim: [f32; 3]) {
        self.common.trim = trim;
    }
}

/// `process_home_command` (G28 in Smoothie mode, G28.2 / `$H` in grbl mode).
pub(super) async fn process_home_command(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) {
    ctx.wait_idle().await;
    // Turn off any compensation transform so Z does not move as XY home (restored after the homing moves).
    let savect = ctx.with(zprobe::save_and_reset_compensation);
    let Some((haxis, z_only, scara)) = with_es(ctx, |es, b| select_axes(es, b, gc)) else {
        ctx.with(|b| b.motion.set_compensation(savect));
        return;
    };
    if haxis == 0 {
        ctx.with(|b| {
            b.log("WARNING: Nothing to home\n");
            b.motion.set_compensation(savect);
        });
        return;
    }
    let (order, corexy, count) =
        with_es(ctx, |es, _| (es.common.homing_order, es.common.corexy, es.homing.len()))
            .unwrap_or((0, false, 0));
    if order != 0 && !scara {
        let mut m = order;
        while m != 0 {
            let a = (m & 7) as usize;
            if a >= 1 && a - 1 < count && has(haxis, a - 1) {
                home(ctx, bit(a - 1)).await;
            }
            if ctx.with(|b| b.halted) {
                break;
            }
            m >>= 3;
        }
    } else if corexy {
        for i in 0..count {
            if has(haxis, i) {
                home(ctx, bit(i)).await;
            }
            if ctx.with(|b| b.halted) {
                break;
            }
        }
    } else {
        home(ctx, haxis).await;
    }
    ctx.with(|b| b.motion.set_compensation(savect));
    let failed = with_es(ctx, |es, b| {
        if b.halted {
            for h in &mut es.homing {
                h.homed = false;
            }
            b.motion.set_homed(false);
            return true;
        }
        set_home_positions(es, b, haxis, z_only || scara);
        b.motion.set_homed(es.is_homed());
        false
    })
    .unwrap_or(true);
    if failed {
        reply.print(if ctx.with(|b| b.grbl) {
            "ALARM: Homing fail\n"
        } else {
            "ERROR: Homing cycle failed\n"
        });
        return;
    }
    let (is_delta, to_origin, x_limit) = with_es(ctx, |es, _| {
        let x_limit = es.homing[0].pin_info.is_some_and(|p| es.endstops[p].limit_enable);
        (es.common.delta, es.common.move_to_origin, x_limit)
    })
    .unwrap_or((false, false, false));
    if !is_delta {
        if to_origin {
            move_to_origin(ctx, haxis).await;
        }
        back_off_home(ctx, haxis).await;
    } else if has(haxis, 2) && (to_origin || x_limit) {
        back_off_home(ctx, haxis).await;
        if to_origin {
            move_to_origin(ctx, haxis).await;
        }
    }
}

/// Axes to home (resetting their homed flags and positions); `(axes, deltas home in Z only, scara)`.
fn select_axes(es: &mut Endstops, b: &mut Board, gc: &Gcode) -> (Axes, bool, bool) {
    let z_only = es.common.delta || es.common.rdelta;
    let speced = "XYZABC".chars().any(|c| gc.has(c));
    let mut haxis = 0;
    if z_only {
        let home_z = !speced || gc.has('X') || gc.has('Y') || gc.has('Z');
        for h in es.homing.iter_mut().skip(3) {
            if h.pin_info.is_some() && (!speced || gc.has(h.axis)) {
                haxis |= bit(h.axis_index);
                h.homed = false;
            }
        }
        if home_z {
            haxis |= bit(2);
            for h in es.homing.iter_mut().take(3) {
                h.homed = false;
            }
            b.motion.reset_axis_position(&[(0, 0.0), (1, 0.0), (2, 0.0)]);
        }
    } else {
        for h in &mut es.homing {
            if h.pin_info.is_none() || (speced && !gc.has(h.axis)) {
                continue;
            }
            haxis |= bit(h.axis_index);
            h.homed = false;
            if es.common.scara {
                // Plausible minimum arm angles, set into axis space for homing.
                b.motion.reset_axis_position(&[(0, -30.0), (1, 30.0), (2, 0.0)]);
            } else {
                b.motion.reset_axis_position(&[(h.axis_index, 0.0)]);
            }
        }
    }
    (haxis, z_only, es.common.scara)
}

/// Positions after a successful cycle (homing position plus offset, delta and SCARA trim, rotary delta actuator
/// angles); `z_only` is the firmware's `home_in_z_only || is_scara` branch (X Y Z all marked homed).
fn set_home_positions(es: &mut Endstops, b: &mut Board, haxis: Axes, z_only: bool) {
    let target = |h: &super::config::HomingAxis| f64::from(h.homing_position + h.home_offset);
    if z_only {
        let ideal: [f64; 3] = std::array::from_fn(|i| target(&es.homing[i]));
        if es.common.scara {
            // Endstop trim through the arm solution: IK of the ideal position, minus trim, FK.
            #[allow(clippy::cast_possible_truncation, reason = "the firmware's float positions")]
            let ideal32 = ideal.map(|v| v as f32);
            let trim = es.common.trim;
            let real = b
                .motion
                .arm_inverse(ideal32)
                .and_then(|a| b.motion.arm_forward([a[0] - trim[0], a[1] - trim[1], a[2] - trim[2]]))
                .unwrap_or(ideal32);
            let real = real.map(f64::from);
            b.motion.reset_axis_position(&[(0, real[0]), (1, real[1]), (2, real[2])]);
        } else if es.common.delta {
            b.motion.reset_axis_position(&[(0, ideal[0]), (1, ideal[1]), (2, ideal[2])]);
            let trim = es.common.trim;
            if trim.iter().any(|t| *t != 0.0) {
                let act = b.motion.executed_actuator_position();
                let real: Vec<(usize, f64)> = (0..3).map(|i| (i, act[i] - f64::from(trim[i]))).collect();
                b.motion.reset_actuator_position(&real);
            }
        } else {
            b.motion.reset_actuator_position(&[(0, ideal[0]), (1, ideal[1]), (2, ideal[2])]);
        }
        for h in es.homing.iter_mut().take(3) {
            h.homed = true;
        }
        for i in 3..es.homing.len() {
            if has(haxis, i) {
                let v = target(&es.homing[i]);
                b.motion.reset_axis_position(&[(i, v)]);
                es.homing[i].homed = true;
            }
        }
    } else {
        for i in 0..es.homing.len() {
            if has(haxis, es.homing[i].axis_index) {
                let v = target(&es.homing[i]);
                b.motion.reset_axis_position(&[(es.homing[i].axis_index, v)]);
                es.homing[i].homed = true;
            }
        }
    }
}

/// `back_off_home`: moves off triggered limit switches after homing.
async fn back_off_home(ctx: &Ctx, haxis: Axes) {
    let Some((is_delta, debounce_ms)) = with_es(ctx, |es, _| {
        es.status = Status::BackOffHome;
        (es.common.delta, es.common.debounce_ms)
    }) else {
        return;
    };
    let mut deltas = [0.0f32; 3];
    let mut rate = 0.0f32;
    let mut set = false;
    if is_delta {
        if let Some((d, r)) = with_es(ctx, |es, _| {
            (signed(es.homing[2].retract, !es.homing[2].home_direction), es.homing[2].slow_rate)
        }) {
            deltas[2] = d;
            rate = r;
            set = true;
        }
    } else {
        for (i, delta) in deltas.iter_mut().enumerate() {
            let limit = with_es(ctx, |es, _| {
                es.homing.get(i).filter(|h| has(haxis, h.axis_index)).and_then(|h| {
                    h.pin_info
                        .filter(|p| es.endstops[*p].limit_enable)
                        .map(|p| (p, h.retract, h.home_direction, h.slow_rate))
                })
            })
            .flatten();
            let Some((p, retract, direction, slow)) = limit else { continue };
            if debounce_ms > 0.0 {
                ctx.sleep_us((f64::from(debounce_ms) * 1000.0) as u64, false).await;
            }
            let pressed = with_es(ctx, |es, b| b.io.pins.get(&es.endstops[p].pin)).unwrap_or(false);
            if pressed {
                *delta = signed(retract, !direction);
                rate = if rate == 0.0 { slow } else { rate.min(slow) };
                set = true;
            }
        }
    }
    if set {
        homing_move(ctx, &deltas, rate, true).await;
    }
    set_status(ctx, Status::NotHoming);
}

/// `move_to_origin`: G0 X0 Y0 in machine coordinates at the slower XY fast rate.
async fn move_to_origin(ctx: &Ctx, haxis: Axes) {
    let Some(rate) = with_es(ctx, |es, _| {
        if !es.common.delta && (!has(haxis, 0) || !has(haxis, 1)) {
            return None;
        }
        es.status = Status::MoveToOrigin;
        Some(es.homing[0].fast_rate.min(es.homing[1].fast_rate) * 60.0)
    })
    .flatten() else {
        return;
    };
    let f = ctx.with(|b| {
        b.robot.push_state();
        b.robot.absolute = true;
        b.robot.next_mcs = true;
        b.robot.from_mm(rate)
    });
    let gc = Gcode {
        letter: CommandLetter::G,
        code: 0,
        subcode: 0,
        args: smallvec![('X', 0.0), ('Y', 0.0), ('F', f)],
        tool_word: false,
    };
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch_gcode(ctx, Source::Internal, &gc, &mut null, true)).await;
    ctx.with(|b| b.robot.pop_state());
    ctx.wait_idle().await;
    set_status(ctx, Status::NotHoming);
}
