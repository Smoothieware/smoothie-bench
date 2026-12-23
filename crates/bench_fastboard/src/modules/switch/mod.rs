//! Switches (`[switch.<name>]`, `Switch.cpp` and the `switch` / `$S` commands of `CommandShell.cpp`): fans,
//! spindles, coolant, power and input buttons.
//!
//! A switch is either an **output** driven by G/M codes (`input_on_command` / `input_off_command`, for example
//! `M106` / `M107`, `M3` / `M5`, `M7`/`M8` / `M9`, `M80` / `M81`) with an `output_type` of `digital`, `hwpwm` or
//! `sigmadeltapwm`, or an **input** (`input_pin`) that queues `output_on_command` / `output_off_command` lines
//! when the bench changes the pin level. Texts, defaults and quirks follow the firmware.
//!
//! Deliberate differences (fast mode):
//! - Input pins are read when the bench changes them (`on_input`), not by the firmware's 50 Hz poll.
use super::Handled;
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply, Source};
use crate::gcode::Gcode;
use instance::{Action, Kind, Output, Switch};
use std::fmt::Write as _;

mod instance;
#[cfg(test)]
mod tests;

/// All switches, in the firmware's lookup order (instance name order).
#[derive(Debug, Clone, Default)]
pub struct Switches {
    list: Vec<Switch>,
}

impl Switches {
    /// Instance names, ascending (`modules`).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.list.iter().map(|s| s.name.clone()).collect();
        names.sort();
        names
    }

    /// From `[switch]` (`Switch::load_switches`); allocates pins and PWM channels.
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Self {
        log.push("DEBUG: configure switches\n".into());
        let subs = cfg.sub_sections("switch");
        if subs.is_empty() {
            log.push("INFO: configure-switch: no switch section found\n".into());
            return Self::default();
        }
        let mut list = Vec::new();
        for (name, keys) in subs {
            if !cfg::boolean(&keys, "enable", false) {
                continue;
            }
            match Switch::configure(&name, &keys, io, log) {
                Some(sw) => list.push(sw),
                None => log.push(format!("INFO: configure-switch: failed to configure switch {name}\n")),
            }
        }
        log.push(format!("INFO: {} switche(s) loaded\n", list.len()));
        Self { list }
    }

    /// `$S name...`: `switch <name> is <0|1>\n` per existing name (nothing for an empty list, like the firmware).
    pub fn states(&self, names: &str) -> String {
        names.split_whitespace().filter_map(|n| self.find(n)).fold(String::new(), |mut out, sw| {
            let _ = writeln!(out, "switch {} is {}", sw.name, u8::from(sw.state));
            out
        })
    }

    /// The switch named `spindle` is on (`get_spindle_state`).
    pub fn spindle_on(&self) -> bool {
        self.find("spindle").is_some_and(|sw| sw.state)
    }

    fn find(&self, name: &str) -> Option<&Switch> {
        self.list.iter().find(|sw| sw.name == name)
    }

    /// Switches whose on or off command matches `gc`, with the action (on wins when both match).
    fn matching(&self, gc: &Gcode) -> Vec<(usize, Action)> {
        self.list
            .iter()
            .enumerate()
            .filter_map(|(i, sw)| match &sw.kind {
                Kind::Output(o) if o.matches(o.on, gc) => Some((i, Action::On)),
                Kind::Output(o) if o.matches(o.off, gc) => Some((i, Action::Off)),
                _ => None,
            })
            .collect()
    }

    /// The `switch` console command (without the `-h` help); returns the text.
    fn command(&mut self, io: &mut Io, args: &str) -> String {
        let mut words = args.split_whitespace();
        let name = words.next().unwrap_or("");
        let value = words.next().unwrap_or("");
        if name.is_empty() {
            if self.list.is_empty() {
                return "No switches found\n".into();
            }
            let text = self.list.iter().fold(String::new(), |mut out, sw| {
                let _ = write!(out, "{}:\n {}\n", sw.name, sw.info(io));
                out
            });
            return text;
        }
        let Some(sw) = self.list.iter_mut().find(|sw| sw.name == name) else {
            return format!("no such switch: {name}\n");
        };
        if value.is_empty() {
            return format!("switch {name} is {}\n", u8::from(sw.state));
        }
        let (ok, cmd) = if value == "on" || value == "off" {
            (sw.set_state(io, value == "on"), "set-state")
        } else {
            (sw.set_value(io, cfg::strtof(value)), "set-value")
        };
        if ok {
            format!("switch {name} set to: {value}\n")
        } else {
            format!("unknown command {cmd}.\n")
        }
    }

    pub(super) fn next_tick_us(&self) -> Option<u64> {
        self.list
            .iter()
            .filter_map(|sw| match &sw.kind {
                Kind::Output(o) => match &o.output {
                    Output::SigmaDelta(sd) => sd.deadline(),
                    _ => None,
                },
                Kind::Input(_) => None,
            })
            .min()
    }

    pub(super) fn tick(&mut self, io: &mut Io) {
        for sw in &mut self.list {
            let Kind::Output(o) = &mut sw.kind else { continue };
            if let Output::SigmaDelta(sd) = &mut o.output {
                if sd.deadline().is_some_and(|t| t <= io.now_us) {
                    sd.sync(io);
                }
            }
        }
    }

    /// `on_halt(true)` of every switch.
    fn halt(&mut self, io: &mut Io) {
        for sw in &mut self.list {
            sw.halt(io);
        }
    }

    /// An input pin changed: momentary / toggle logic; returns the command lines to queue.
    fn input_changed(&mut self, io: &Io, pin: u8) -> Vec<String> {
        let mut lines = Vec::new();
        for sw in &mut self.list {
            let Kind::Input(input) = &mut sw.kind else { continue };
            if input.pin.index != pin {
                continue;
            }
            let current = io.pins.get(&input.pin);
            if current == input.pin_state {
                continue;
            }
            input.pin_state = current;
            let changed = if current {
                sw.state = if input.toggle { !sw.state } else { true };
                true
            } else if input.toggle {
                false
            } else {
                sw.state = false;
                true
            };
            if changed {
                let line = if sw.state { &input.on_command } else { &input.off_command };
                if !line.is_empty() {
                    lines.push(line.clone());
                }
            }
        }
        lines
    }
}

/// G-code handler: every switch whose command matches runs (each waits for the queue to empty first).
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, _reply: &mut Reply) -> Handled {
    let hits = ctx.with(|b| b.modules.switches.matching(gc));
    if hits.is_empty() {
        return Ok(false);
    }
    for (index, action) in hits {
        if ctx.with(|b| b.modules.switches.list[index].needs_wait(gc, action)) {
            ctx.wait_idle().await;
        }
        ctx.with(|b| {
            let Board { modules, io, .. } = &mut *b;
            modules.switches.list[index].apply(io, gc, action);
        });
    }
    Ok(true)
}

/// `switch` (list, get, set) and `$S` commands; `None` for other commands.
#[allow(clippy::unused_async)] // Same signature as the other module handlers, which wait.
pub async fn handle_command(ctx: &Ctx, name: &str, args: &str, reply: &mut Reply) -> Option<bool> {
    match name {
        "switch" => {
            if args == "-h" {
                reply.print(
                    "list switches or get/set named switch. if 2nd parameter is on/off it sets state if it is numeric it sets value\n",
                );
                return Some(true);
            }
            ctx.with(|b| {
                let Board { modules, io, .. } = &mut *b;
                reply.print(modules.switches.command(io, args));
            });
            Some(true)
        }
        "$S" => {
            if args == "-h" {
                reply.print("returns switch poll query\n");
                return Some(true);
            }
            ctx.with(|b| reply.print(b.modules.switches.states(args)));
            Some(false)
        }
        _ => None,
    }
}

/// `on_halt(true)`: outputs go to `halt_set_to` (hwpwm to `startup_value`) unless `ignore_on_halt`.
pub fn on_halt(b: &mut Board) {
    let Board { modules, io, .. } = b;
    modules.switches.halt(io);
}

/// An input pin changed: input switches update their state and queue their command line (`Source::Internal`).
pub fn on_input(b: &mut Board, pin: u8) {
    let Board { modules, io, inbox, .. } = b;
    for line in modules.switches.input_changed(io, pin) {
        inbox.push_back((Source::Internal, line));
    }
}
