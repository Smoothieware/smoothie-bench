//! Kill button (`KillButton.cpp`): `[kill button]` input that halts the board, optional unkill (hold 2 s) and
//! toggle (latching E-stop) modes. SmoothieV2 has no M112 handler, so M112 stays unhandled as in the firmware.
//!
//! The firmware runs a state machine at 5 Hz. The fast board has no periodic hook for this module, so the
//! machine is advanced at every input edge (and after every unhalt): the 200 ms ticks missed since the last
//! evaluation are replayed with the previous button level, then one tick runs at once with the new level. A
//! press therefore halts at the edge instead of up to 200 ms later, and a held unkill fires when the button is
//! released (or at the next edge) instead of exactly 2.2 s after the press.
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::engine::Board;
use crate::pins::PinSpec;

/// Tick period, µs (SlowTicker at 5 Hz).
const TICK_US: u64 = 200_000;
/// Missed ticks replayed at most (the machine settles within a dozen ticks at a constant level).
const MAX_REPLAY: u64 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    KillButtonDown,
    KilledButtonDown,
    KilledButtonUp,
    UnkillButtonDown,
    UnkillTimingButtonDown,
    UnkillFire,
    UnkilledButtonDown,
}

/// Kill button state.
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware's KillButton fields")]
pub struct KillButton {
    pin: PinSpec,
    unkill_enable: bool,
    toggle_enable: bool,
    state: State,
    estop_still_pressed: bool,
    unkill_timer: u32,
    /// Button logical level (`kill_button.get()`) since `level_since_us`; false = pressed.
    level: bool,
    /// Last tick time evaluated.
    last_tick_us: u64,
}

impl KillButton {
    /// `None` when the kill button is not enabled.
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        log.push("DEBUG: configure kill button\n".to_owned());
        let button = Self::from_config(cfg, io);
        if button.is_none() {
            log.push("INFO: No kill button enabled\n".to_owned());
        }
        button
    }

    fn from_config(cfg: &Cfg, io: &mut Io) -> Option<Self> {
        if !cfg.has_section("kill button") {
            return None;
        }
        let keys = cfg.section("kill button");
        if !cfg::boolean(&keys, "enable", false) {
            return None;
        }
        let unkill_enable = cfg::boolean(&keys, "unkill_enable", true);
        let toggle_enable = cfg::boolean(&keys, "toggle_enable", false);
        let pin = PinSpec::parse(&cfg::string(&keys, "pin", "nc"))?;
        io.pins.add_input(&pin);
        Some(Self {
            pin,
            unkill_enable,
            toggle_enable,
            state: State::Idle,
            estop_still_pressed: false,
            unkill_timer: 0,
            level: io.pins.get(&pin),
            last_tick_us: io.now_us,
        })
    }

    /// One `button_tick` with button level `up` (true = not pressed).
    fn tick(&mut self, b: &mut Board, up: bool) {
        let killed = b.halted;
        self.state = match self.state {
            State::Idle if !up => State::KillButtonDown,
            State::Idle if self.unkill_enable && !self.toggle_enable && killed => State::KilledButtonUp,
            State::KillButtonDown if killed => State::KilledButtonDown,
            State::KilledButtonDown if up => State::KilledButtonUp,
            State::KilledButtonDown if self.toggle_enable && !killed => {
                self.estop_still_pressed = true;
                State::KillButtonDown
            }
            State::KilledButtonUp => {
                let mut next = if killed { State::KilledButtonUp } else { State::Idle };
                if self.unkill_enable {
                    if self.toggle_enable {
                        next = State::UnkillFire;
                    } else if !up {
                        next = State::UnkillButtonDown;
                    }
                }
                next
            }
            State::UnkillButtonDown => {
                self.unkill_timer = 0;
                State::UnkillTimingButtonDown
            }
            State::UnkillTimingButtonDown => {
                self.unkill_timer += 1;
                let mut next = State::UnkillTimingButtonDown;
                if self.unkill_timer > 5 * 2 {
                    next = State::UnkillFire;
                } else if up {
                    self.unkill_timer = 0;
                }
                if !killed {
                    next = State::Idle;
                }
                next
            }
            State::UnkillFire if !killed => State::UnkilledButtonDown,
            State::UnkilledButtonDown if up => State::Idle,
            s => s,
        };
        match self.state {
            State::KillButtonDown if !killed => {
                b.halt();
                if self.estop_still_pressed {
                    b.broadcast("WARNING: ESTOP is still latched, unlatch ESTOP to clear HALT\n");
                    self.estop_still_pressed = false;
                } else {
                    b.broadcast("ALARM: Kill button pressed - reset, $X or M999 to clear HALT\n");
                }
            }
            State::UnkillFire if killed => {
                b.unhalt();
                b.broadcast("UnKill button pressed Halt cleared\n");
            }
            _ => {}
        }
    }

    /// Replays the ticks missed since the last evaluation, then evaluates now with the current level.
    fn catch_up(&mut self, b: &mut Board) {
        let now = b.io.now_us;
        let first = (self.last_tick_us / TICK_US + 1) * TICK_US;
        if first <= now {
            let missed = (now - first) / TICK_US + 1;
            for _ in 0..missed.min(MAX_REPLAY) {
                let level = self.level;
                self.tick(b, level);
            }
        }
        self.last_tick_us = now;
        self.level = b.io.pins.get(&self.pin);
        let level = self.level;
        self.tick(b, level);
        // Settle the transitions that only depend on the level and the halt state (the next ticks would take
        // them anyway); stop at the timed unkill hold, which needs real ticks.
        for _ in 0..8 {
            let before = self.state;
            if before == State::UnkillTimingButtonDown {
                break;
            }
            self.tick(b, level);
            if self.state == before {
                break;
            }
        }
    }
}

fn run(b: &mut Board) {
    // Taken out while it runs: `halt` / `unhalt` re-enter the modules (and this function) through their hooks.
    let Some(mut button) = b.modules.kill.take() else { return };
    button.catch_up(b);
    b.modules.kill = Some(button);
}

/// Input edge: advance the state machine.
pub fn on_input(b: &mut Board, pin: u8) {
    if b.modules.kill.as_ref().is_some_and(|k| k.pin.index == pin) {
        run(b);
    }
}

/// After an unhalt from another source (M999, `$X`): a latched toggle button re-halts at once.
pub(super) fn after_unhalt(b: &mut Board) {
    run(b);
}

#[cfg(test)]
mod tests {
    use super::super::endstops::tests::{board, drive, pin, run_line};
    use super::State;

    const CONFIG: &str = "[kill button]\nenable = true\npin = PJ12^\n";
    const TOGGLE: &str = "[kill button]\nenable = true\npin = PJ12^\ntoggle_enable = true\n";

    #[test]
    fn configures_and_logs() {
        let (t, log) = board("[kill button]\nenable = false\npin = PJ12\n");
        assert!(t.board.borrow().modules.kill.is_none());
        assert!(log.iter().any(|l| l == "INFO: No kill button enabled\n"));
        let (t, _) = board(CONFIG);
        let b = t.board.borrow();
        let k = b.modules.kill.as_ref().expect("kill button");
        assert!(k.unkill_enable && !k.toggle_enable);
        assert_eq!(k.state, State::Idle);
    }

    #[test]
    fn press_halts_and_hold_unkills() {
        let (mut t, _) = board(CONFIG);
        let pin = pin("PJ12");
        // Pressed = low on a pull-up input.
        drive(&mut t, 50_000, pin, Some(false));
        assert!(t.board.borrow().halted);
        // Released, then held for 3 s while halted: unkill fires (at the release edge in fast mode).
        drive(&mut t, 400_000, pin, Some(true));
        drive(&mut t, 1_000_000, pin, Some(false));
        drive(&mut t, 4_000_000, pin, Some(true));
        assert!(!t.board.borrow().halted, "unkill after a long hold");
    }

    #[test]
    fn short_press_does_not_unkill() {
        let (mut t, _) = board(CONFIG);
        let pin = pin("PJ12");
        drive(&mut t, 50_000, pin, Some(false));
        drive(&mut t, 400_000, pin, Some(true));
        drive(&mut t, 1_000_000, pin, Some(false));
        drive(&mut t, 1_500_000, pin, Some(true));
        assert!(t.board.borrow().halted);
    }

    #[test]
    fn toggle_relatches_after_m999() {
        let (mut t, _) = board(TOGGLE);
        let pin = pin("PJ12");
        drive(&mut t, 50_000, pin, Some(false));
        assert!(t.board.borrow().halted);
        // Let the 5 Hz ticks latch the button (KillButtonDown, then KilledButtonDown) before M999.
        drive(&mut t, 500_000, pin, Some(false));
        let reply = run_line(&mut t, "M999");
        assert!(reply.contains("ok"), "{reply}");
        assert!(t.board.borrow().halted, "still latched: halted again");
        // Releasing the latch clears the halt (toggle unkill).
        drive(&mut t, 2_000_000, pin, Some(true));
        assert!(!t.board.borrow().halted);
    }
}
