//! Independent secondary motor alignment (Endstops::move_slaved_axis).
use super::{with_es, Ctx, Gcode, Reply};
use bench_wire::event::MovePiece;

/// Check the primary and secondary switches in firmware order before G28.7.
pub(super) async fn home(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) {
    if gc.args.len() != 1 {
        reply.print("G28.7 requires one axis argument (XYZ)\n");
        return;
    }
    let Some(a) = ['X', 'Y', 'Z'].into_iter().position(|c| gc.has(c)) else {
        reply.print("axis argument must be one of XYZ\n");
        return;
    };
    let plan = with_es(ctx, |es, b| {
        let axis = char::from(b"XYZ"[a]);
        let primary = &es.homing[a];
        let Some(slot) = b.motion.slave_slot(a).filter(|_| primary.pin_info.is_some()) else {
            reply.print(format!("error: axis {axis} ({a}) does not have a slaved axis\n"));
            return None;
        };
        if !primary.homed {
            reply.print(format!("error: The primary axis {axis} ({a}) has not been homed\n"));
            return None;
        }
        let mut switch = None;
        for pin in es.endstops.iter().filter(|pin| pin.axis_index == slot) {
            if pin.limit_enable {
                reply.print(format!("error: limit must not be enabled for the endstop {slot}\n"));
                return None;
            }
            switch = Some(pin);
        }
        match switch {
            None => reply.print(format!("error: The slaved axis {slot} has no assigned endstop\n")),
            Some(pin) if b.io.pins.get(&pin.pin) => reply.print(format!(
                "error: endstop {slot} is already triggered, please adjust so it is not triggered at the same time as the primary endstop\n"
            )),
            Some(pin) => return Some((slot, pin.pin.clone(), primary.clone(), es.common.trim[a])),
        }
        None
    }).flatten();
    let Some((slot, pin, primary, trim)) = plan else { return };
    let spm = ctx.with(|b| b.motion.steps_per_mm()[a]) as f32;
    let rate = ((spm * primary.slow_rate).round() as u32).max(1);
    let steps = (spm * 20.0).round() as u32;
    let direction = primary.home_direction;
    reply.print(format!(
        "issuing {steps} steps at a rate of {rate} steps/sec on the {} axis, direction {}\n",
        char::from(slot as u8),
        u8::from(direction)
    ));
    let delay = u64::from(1_000_000 / rate).max(1);
    let mut moved = 0;
    while moved < steps {
        if ctx.with(|b| b.halted) {
            return;
        }
        if ctx.with(|b| b.io.pins.get(&pin)) {
            break;
        }
        pulse(ctx, slot, direction, delay).await;
        moved += 1;
    }
    if moved == steps {
        reply.print(format!("error: endstop {slot} was not triggered, please make sure it is within 20.000000 mm, or try again\n"));
        return;
    }
    reply.print(format!("Actuator {slot}, moved {moved} steps, {:.4} mm to endstop\n", moved as f32 / spm));
    if gc.arg(primary.axis).unwrap_or_default() != 0.0 && trim != 0.0 {
        moved = (trim * spm).round() as u32;
        reply.print(format!("Actuator {slot}, adjusted {moved} steps, {:.4} mm\n", moved as f32 / spm));
    }
    for _ in 0..moved {
        if ctx.with(|b| b.halted) {
            return;
        }
        pulse(ctx, slot, !direction, delay).await;
    }
}

/// A manual pulse bypasses the planner. Only the secondary counter changes.
async fn pulse(ctx: &Ctx, slot: usize, negative: bool, delay: u64) {
    ctx.with(|b| {
        let mut deltas = [0; 6];
        deltas[slot] = if negative { -1 } else { 1 };
        let piece = MovePiece { deltas, continuing_feed: 0, duration_us: 1, shape: 1.0 };
        b.io.channel.piece(b.io.now_us, &piece);
    });
    ctx.sleep_us(delay + 4, true).await;
}
