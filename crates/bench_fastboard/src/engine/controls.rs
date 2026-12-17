//! Bench controls applied to the board (`read_controls` of the firmware adapter): pace grants, input overrides
//! with their observation reports, probe/homing ready acknowledgements, input-drain fences and Hello requests.
use super::Board;
use crate::channel::{Control, InputReport};

/// Bookkeeping of the last override of one pin (`ForcedInput` of the adapter).
#[derive(Debug, Clone, Copy, Default)]
pub struct InputCommand {
    /// Counter of applied overrides.
    pub command_id: u64,
    /// Header time of the override.
    pub requested_at: u64,
}

/// Applies a batch of controls. At most one override per pin per batch is applied; a second one for the same
/// pin waits for the next batch, so modules observe every edge (returned as the leftover controls).
pub fn apply(b: &mut Board, controls: Vec<Control>) -> Vec<Control> {
    let mut changed = Vec::new();
    let mut rest = Vec::new();
    let mut deferring = false;
    for control in controls {
        if deferring {
            rest.push(control);
            continue;
        }
        match control {
            Control::Input { pin, level, requested_at } => {
                if changed.contains(&pin) {
                    deferring = true;
                    rest.push(Control::Input { pin, level, requested_at });
                    continue;
                }
                changed.push(pin);
                apply_input(b, pin, level, requested_at);
            }
            Control::Pace { limit_us, support } => b.io.channel.set_pace(limit_us, support),
            Control::ProbeReady { pin, token } => b.acks.push((pin, token)),
            Control::InputDrain(payload) => {
                let now = b.io.now_us;
                b.io.channel.input_drain(now, &payload);
            }
            Control::Hello => b.hello_pending = true,
        }
    }
    for pin in changed {
        crate::modules::on_input(b, pin);
    }
    rest
}

fn apply_input(b: &mut Board, pin: u8, level: Option<bool>, requested_at: u64) {
    let now = b.io.now_us;
    let index = usize::from(pin);
    if index >= b.inputs.len() {
        return;
    }
    b.input_counter += 1;
    let command = InputCommand { command_id: b.input_counter, requested_at };
    b.inputs[index] = command;
    b.io.pins.force(pin, level);
    let code = level.map_or(2, u8::from);
    let report = |read: bool| InputReport {
        level: code,
        read,
        command_id: command.command_id,
        requested_at,
        observed_at: now,
    };
    b.io.channel.input_report(now, pin, report(false));
    // Every input a module allocated is polled continuously by the firmware (endstops, probe, kill button,
    // switch inputs), so a forced level is observed at once in simulated time.
    if level.is_some() && b.io.pins.is_input(pin) {
        b.io.channel.input_report(now, pin, report(true));
    }
}
