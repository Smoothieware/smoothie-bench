//! Advancing simulated time: motion pieces, module ticks, keyframes. Every step ends exactly at a point where
//! something may change (a block boundary, a module tick, a keyframe, a sleeping command's deadline, the grant).
use super::{Board, KEYFRAME_US};
use crate::modules;
use crate::motion::MotionOutput;

/// The next time the engine must stop at, at most `limit`.
pub fn next_stop(b: &Board, limit: u64) -> u64 {
    let now = b.io.now_us;
    let mut stop = limit.min(b.next_keyframe_us);
    // A wake time already reached is stale (its waiter has resumed): it must not pin the stop at `now`.
    let wake = b.wake_at.filter(|&w| w > now);
    for candidate in [b.motion.next_change_us(now), modules::next_tick_us(b), wake].into_iter().flatten() {
        stop = stop.min(candidate.max(now));
    }
    stop
}

/// Advances to `until` (≥ now): emits whole-move pieces, lets modules see them, runs due ticks and keyframes.
pub fn advance(b: &mut Board, until: u64) {
    let until = until.max(b.io.now_us);
    let mut outputs = std::mem::take(&mut b.outputs);
    outputs.clear();
    b.motion.advance(until, &mut outputs);
    for output in &outputs {
        match output {
            MotionOutput::Piece { start_us, piece, .. } => {
                b.io.now_us = b.io.now_us.max(*start_us);
                // A paired motor follows physical steps, never a second planner coordinate.
                let mut physical = *piece;
                for primary in 0..3 {
                    if let Some(slot) = b.motion.slave_slot(primary) {
                        physical.deltas[slot] = piece.deltas[primary];
                    }
                }
                b.io.channel.piece(*start_us, &physical);
            }
            MotionOutput::BlockStarted { at_us, .. } => {
                b.io.now_us = b.io.now_us.max(*at_us);
                if !b.robot.motors_enabled {
                    enable_motors(b, true);
                }
            }
            MotionOutput::BlockFinished { at_us, tag } => {
                b.io.now_us = b.io.now_us.max(*at_us);
                b.robot.retire_tags_before(*tag);
            }
        }
        modules::on_motion(b, output);
    }
    b.outputs = outputs;
    b.io.now_us = until;
    if modules::next_tick_us(b).is_some_and(|t| t <= until) {
        modules::tick(b);
    }
    if until >= b.next_keyframe_us {
        keyframe(b);
        b.next_keyframe_us = until + KEYFRAME_US;
    }
}

/// `M17` / first move (true), `M18`/`M84` (false): drives every enable pin.
pub fn enable_motors(b: &mut Board, on: bool) {
    b.robot.motors_enabled = on;
    for spec in b.robot.enable_pins.clone() {
        b.io.set_logical(&spec, on);
    }
}

/// The 2 s full report: new pin declarations, State, forced Pace.
pub fn keyframe(b: &mut Board) {
    declare_new_pins(b);
    let now = b.io.now_us;
    let parts = state_parts(b);
    b.io.channel.state(now, &parts);
    b.io.channel.report_pace(now, true);
}

/// State keyframe content.
pub fn state_parts(b: &Board) -> crate::channel::StateParts {
    let mut parts = b.io.state_parts();
    parts.channels = modules::state_channels(b);
    parts
}

/// `N` lines for pins allocated since the last declaration.
pub fn declare_new_pins(b: &mut Board) {
    let new = b.io.pins.take_new_declarations();
    if new.is_empty() || !b.io.started {
        return;
    }
    let text: String = new.into_iter().map(|(index, direction)| pin_declaration(index, direction)).collect();
    let now = b.io.now_us;
    b.io.channel.declare(&text, now);
}

/// One `N <index> P<port><bit> in|out` line.
pub fn pin_declaration(index: u8, direction: crate::pins::PinDirection) -> String {
    let dir = match direction {
        crate::pins::PinDirection::Input => "in",
        crate::pins::PinDirection::Output => "out",
    };
    format!("N {index} {} {dir}\n", crate::pins::pin_name(index))
}
