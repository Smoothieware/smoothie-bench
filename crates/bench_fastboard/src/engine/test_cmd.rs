//! The `test` shell command (`CommandShell::test_cmd`): jog, square and circle patterns through the G-code
//! dispatcher (output discarded), and raw, acc and pulse steps on one actuator.
//!
//! The firmware's raw steps are single pulses at a fixed rate with no acceleration; the fast board makes the same
//! steps as one actuator-only block without segmentation (the planner accelerates it), so the motor ends at the
//! same step count but the move takes a little longer. `test pulse` makes one step forward per iteration.
use super::config_set::shift_parameter;
use super::{dispatch, Ctx, Reply, Sink, Source};
use crate::cfg;
use crate::gcode::{CommandLetter, Gcode};
use crate::motion::LineRequest;

/// `strtol(s, NULL, 10)`: optional sign and leading digits, 0 otherwise.
fn strtol(s: &str) -> i64 {
    let t = s.trim_start();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let v = digits[..end].parse::<i64>().unwrap_or(0);
    if neg {
        -v
    } else {
        v
    }
}

/// One G-code through the dispatcher with its output discarded (`THEDISPATCHER->dispatch(nullos, ...)`).
async fn g(ctx: &Ctx, code: u16, args: &[(char, f32)]) {
    let mut gc = Gcode {
        letter: CommandLetter::G,
        code,
        subcode: 0,
        args: smallvec::SmallVec::new(),
        tool_word: false,
    };
    gc.args.extend(args.iter().copied());
    let mut null = Reply::new(Sink::Null);
    Box::pin(dispatch::dispatch_gcode(ctx, Source::Internal, &gc, &mut null, false)).await;
}

fn halted(ctx: &Ctx) -> bool {
    ctx.with(|b| b.halted)
}

/// `test [jog|circle|square|raw|acc|pulse] ...`.
pub async fn test(ctx: &Ctx, args: &str, reply: &mut Reply) {
    if halted(ctx) {
        reply.no_response = true;
        reply.print("error:Alarm lock\n");
        return;
    }
    ctx.with(|b| b.robot.push_state());
    run(ctx, args, reply).await;
    ctx.wait_idle().await;
    ctx.with(|b| b.robot.pop_state());
}

async fn run(ctx: &Ctx, args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let what = shift_parameter(&mut params);
    let feed = || ctx.with(|b| b.robot.feed_rate);
    match what.as_str() {
        "jog" => {
            let mut axis = shift_parameter(&mut params);
            let no_arm = axis == "-d";
            if no_arm {
                axis = shift_parameter(&mut params);
            }
            let dist = shift_parameter(&mut params);
            let iters = shift_parameter(&mut params);
            let speed = shift_parameter(&mut params);
            if axis.is_empty() || dist.is_empty() || iters.is_empty() {
                reply.print("usage: jog [-d] axis distance iterations [feedrate]\n");
                return;
            }
            if no_arm {
                ctx.with(|b| b.unsupported("test jog -d (moves with the arm solution disabled)"));
            }
            let d = cfg::strtof(&dist);
            let f = if speed.is_empty() { feed() } else { cfg::strtof(&speed) };
            let n = strtol(&iters);
            let letter = axis.chars().next().unwrap_or('X').to_ascii_uppercase();
            ctx.with(|b| b.robot.absolute = false);
            let mut toggle = false;
            for _ in 0..n.max(0) {
                g(ctx, 1, &[('F', f), (letter, if toggle { -d } else { d })]).await;
                if halted(ctx) {
                    break;
                }
                toggle = !toggle;
            }
        }
        "circle" => {
            let radius = shift_parameter(&mut params);
            let iters = shift_parameter(&mut params);
            let speed = shift_parameter(&mut params);
            if radius.is_empty() || iters.is_empty() {
                reply.print("usage: circle radius iterations [feedrate]\n");
                return;
            }
            let r = cfg::strtof(&radius);
            let n = strtol(&iters);
            let f = if speed.is_empty() { feed() } else { cfg::strtof(&speed) };
            ctx.with(|b| b.robot.absolute = false);
            g(ctx, 1, &[('X', -r), ('F', f)]).await;
            ctx.with(|b| b.robot.absolute = true);
            for _ in 0..n.max(0) {
                if halted(ctx) {
                    break;
                }
                g(ctx, 2, &[('I', r), ('J', 0.0), ('F', f)]).await;
            }
            if !halted(ctx) {
                ctx.with(|b| b.robot.absolute = false);
                g(ctx, 1, &[('X', r), ('F', f)]).await;
                ctx.with(|b| b.robot.absolute = true);
            }
        }
        "square" => {
            let size = shift_parameter(&mut params);
            let iters = shift_parameter(&mut params);
            let speed = shift_parameter(&mut params);
            if size.is_empty() || iters.is_empty() {
                reply.print("usage: square size iterations [feedrate]\n");
                return;
            }
            let d = cfg::strtof(&size);
            let f = if speed.is_empty() { feed() } else { cfg::strtof(&speed) };
            let n = strtol(&iters);
            ctx.with(|b| b.robot.absolute = false);
            for _ in 0..n.max(0) {
                g(ctx, 1, &[('X', d), ('F', f)]).await;
                g(ctx, 1, &[('Y', d)]).await;
                g(ctx, 1, &[('X', -d)]).await;
                g(ctx, 1, &[('Y', -d)]).await;
                if halted(ctx) {
                    break;
                }
            }
        }
        "raw" | "acc" => raw(ctx, what == "acc", &mut params, reply).await,
        "pulse" => pulse(ctx, &mut params, reply).await,
        _ => reply.print(
            "usage:\n test jog axis distance iterations [feedrate]\n test square size iterations [feedrate]\n \
             test circle radius iterations [feedrate]\n test raw axis steps steps/sec\n test acc axis units \
             units/sec\n test pulse axis iterations\n",
        ),
    }
}

/// The actuator index of an axis word (`ax >= 'X' ? ax - 'X' : ax - 'A' + 3`), or the firmware's error.
fn actuator(ctx: &Ctx, axis: &str, reply: &mut Reply) -> Option<(usize, char)> {
    let ax = axis.chars().next()?.to_ascii_uppercase();
    let code = u32::from(ax);
    let a = if ax >= 'X' { code.wrapping_sub(u32::from('X')) } else { code.wrapping_sub(u32::from('A')) + 3 }
        as u8;
    if a > 5 {
        reply.print("error: axis must be x, y, z, a, b, c\n");
        return None;
    }
    if usize::from(a) >= ctx.with(|b| b.motion.axis_count()) {
        reply.print("error: axis is out of range\n");
        return None;
    }
    Some((usize::from(a), ax))
}

/// Moves actuator `a` by `steps` at `steps_per_s` as one block (actuator-linear, no segmentation).
async fn step_actuator(ctx: &Ctx, a: usize, steps: i64, steps_per_s: f64) {
    ctx.wait_idle().await;
    ctx.with(|b| {
        let spm = b.motion.steps_per_mm()[a];
        #[allow(clippy::cast_precision_loss)]
        let delta_mm = steps as f64 / spm;
        let mut target = b.motion.milestone().to_vec();
        let start = target.clone();
        if a < 3 && b.motion.is_delta() {
            let act = b.motion.executed_actuator_position();
            #[allow(clippy::cast_possible_truncation)]
            let mut xyz = [act[0] as f32, act[1] as f32, act[2] as f32];
            #[allow(clippy::cast_possible_truncation)]
            {
                xyz[a] += delta_mm as f32;
            }
            let Some(cart) = b.motion.arm_forward(xyz) else { return };
            for i in 0..3 {
                target[i] = f64::from(cart[i]);
            }
        } else {
            target[a] += delta_mm;
        }
        let actuator_speed = steps_per_s / spm;
        let rate = if a < 3 {
            let cart: f64 = (0..3).map(|i| (target[i] - start[i]).powi(2)).sum::<f64>().sqrt();
            cart * actuator_speed / delta_mm.abs()
        } else {
            actuator_speed
        };
        let tag = b.robot.tag(crate::robot::TagInfo { s_value: 0.0, seek: true });
        let request = LineRequest { target, rate_mm_s: rate, seek: true, no_segmentation: true, tag };
        let _ = b.motion.append_line(&request);
    });
    ctx.wait_idle().await;
}

async fn raw(ctx: &Ctx, acc: bool, params: &mut String, reply: &mut Reply) {
    let axis = shift_parameter(params);
    let stepstr = shift_parameter(params);
    let rate = shift_parameter(params);
    if axis.is_empty() || stepstr.is_empty() || rate.is_empty() {
        reply.print("usage: raw axis steps steps/sec\n");
        return;
    }
    let Some((a, ax)) = actuator(ctx, &axis, reply) else { return };
    let mut steps = strtol(&stepstr);
    let negative = steps < 0;
    steps = steps.abs();
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let mut sps = strtol(&rate) as u32;
    if acc {
        let spm = ctx.with(|b| b.motion.steps_per_mm()[a]) as f32;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            steps = (spm * steps as f32).round() as i64;
            sps = (spm * sps as f32).round() as u32;
        }
    }
    let sps = sps.max(1);
    reply.print(format!("issuing {steps} steps at a rate of {sps} steps/sec on the {ax} axis\n"));
    step_actuator(ctx, a, if negative { -steps } else { steps }, f64::from(sps)).await;
}

async fn pulse(ctx: &Ctx, params: &mut String, reply: &mut Reply) {
    let axis = shift_parameter(params);
    let reps = shift_parameter(params);
    if axis.is_empty() {
        reply.print("error: Need axis [iterations]\n");
        return;
    }
    let Some((a, _)) = actuator(ctx, &axis, reply) else { return };
    let n = if reps.is_empty() { 1 } else { strtol(&reps) };
    for _ in 0..n.max(0) {
        if halted(ctx) {
            break;
        }
        reply.print("// leading edge should step\n");
        step_actuator(ctx, a, 1, 1000.0).await;
        ctx.sleep_us(5_000_000, false).await;
        reply.print("// trailing edge should not step\n");
        if halted(ctx) {
            break;
        }
        ctx.sleep_us(5_000_000, false).await;
    }
}

/// `Pin::external_index` of the host build: `P` + port `A..K` + optional `.`/`_` + pin `0..15`, nothing after.
fn pin_index(name: &str) -> Option<u8> {
    let b = name.as_bytes();
    if b.len() < 3 || !b[0].eq_ignore_ascii_case(&b'P') {
        return None;
    }
    let port = b[1].to_ascii_uppercase().checked_sub(b'A').filter(|p| *p <= 10)?;
    let mut rest = &name[2..];
    if rest.starts_with(['.', '_']) {
        rest = &rest[1..];
    }
    if !rest.starts_with(|c: char| c.is_ascii_digit()) || !rest.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let pin = rest.parse::<u32>().ok().filter(|p| *p <= 15)?;
    u8::try_from(u32::from(port) * 16 + pin).ok()
}

/// `gpio PA1 [in|out on|off [ms]]` (host build: pins are slots of the simulated port table).
pub async fn gpio(ctx: &Ctx, args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let gpio = shift_parameter(&mut params);
    let dir = shift_parameter(&mut params);
    if gpio.is_empty() {
        reply.print("incorrect usage\n");
        return;
    }
    let physical = gpio.trim_end_matches(['!', 'o', '^', 'v', '-']);
    let Some(index) = pin_index(physical) else {
        reply.print(format!("Illegal pin name: {gpio}\n"));
        return;
    };
    if ctx.with(|b| b.io.pins.declared().any(|(i, _)| i == index)) {
        reply.print(format!("Pin is already allocated: {gpio}\n"));
        return;
    }
    // `Pin::from_string` accepts only the modifier characters after the number.
    let suffix = &gpio[physical.len()..];
    let valid = suffix.chars().all(|c| "!^v-o".contains(c));
    let inverted = suffix.contains('!');
    let name = format!("P{}{}{}", char::from(b'A' + index / 16), index % 16, if inverted { "!" } else { "" });
    if dir.is_empty() || dir == "in" || dir == "i" {
        if !valid {
            reply.print("Not a valid GPIO\n");
            return;
        }
        reply.print(format!("{name}\n"));
        return;
    }
    if dir == "out" || dir == "o" {
        let v = shift_parameter(&mut params);
        if v.is_empty() {
            reply.print("on|off required\n");
            return;
        }
        if !valid {
            reply.print("Not a valid GPIO\n");
            return;
        }
        reply.print(format!("{name}: was set to {v}\n"));
        let timeout = shift_parameter(&mut params);
        let ms = if timeout.is_empty() { 2000 } else { strtol(&timeout).clamp(0, i64::from(u32::MAX)) };
        ctx.sleep_us(u64::try_from(ms).unwrap_or(0) * 1000, false).await;
        return;
    }
    reply.print("incorrect usage\n");
}

/// `setregs MOTOR r1,r2,r3,r4,r5`: the bench board has no TMC driver objects, so the values go nowhere (as on the
/// firmware host build with external drivers) and only the replies are made.
pub fn setregs(ctx: &Ctx, args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let m = strtol(&shift_parameter(&mut params));
    let motors = ctx.with(|b| b.motion.axis_count());
    if m >= i64::try_from(motors).unwrap_or(i64::MAX) {
        reply.print("invalid motor number\n");
    } else if params.is_empty() {
        reply.print("invalid no registers\n");
    } else if params.split(',').count() == 5 {
        reply.print(format!("registers temporarily set for motor {m}\n"));
    } else {
        reply.print("invalid - 5 registers required\n");
    }
}
