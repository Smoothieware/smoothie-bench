//! Kill button (`KillButton.cpp`): `[kill button]` input that halts the board, optional unkill (hold 2 s) and
//! toggle (latching E-stop) modes. SmoothieV2 has no M112 handler, so M112 stays unhandled as in the firmware.
//!
//! The input becomes visible to the button at a 5 Hz tick. A latch still reasserts immediately
//! on an explicit unhalt so a pending move cannot start while the switch is locked.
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

    fn next_sample(&self) -> u64 {
        (self.last_tick_us / TICK_US + 1) * TICK_US
    }

    fn sample_due(&mut self, b: &mut Board) {
        let now = b.io.now_us;
        let first = self.next_sample();
        if first <= now {
            let missed = (now - first) / TICK_US + 1;
            let level = b.io.pins.get(&self.pin);
            for _ in 0..missed.min(MAX_REPLAY) {
                self.tick(b, level);
            }
        }
        self.last_tick_us = now;
    }
}

pub(super) fn next_tick_us(b: &Board) -> Option<u64> {
    b.modules.kill.as_ref().map(KillButton::next_sample)
}

pub(super) fn tick(b: &mut Board) {
    if next_tick_us(b).is_some_and(|t| t <= b.io.now_us) {
        let Some(mut button) = b.modules.kill.take() else { return };
        button.sample_due(b);
        b.modules.kill = Some(button);
    }
}

/// Do not start motion with a latched toggle after an explicit M999.
pub(super) fn after_unhalt(b: &mut Board) {
    let Some(mut button) = b.modules.kill.take() else { return };
    if button.toggle_enable && button.state == State::KilledButtonDown && !b.io.pins.get(&button.pin) {
        button.tick(b, false);
    }
    b.modules.kill = Some(button);
}

#[cfg(test)]
mod tests {
    use super::super::endstops::tests::{board, drive, pin, run_line};
    use super::State;

    const CONFIG: &str = "[kill button]\nenable = true\npin = PJ12^\n";
    const TOGGLE: &str = "[kill button]\nenable = true\npin = PJ12^\ntoggle_enable = true\n";

    #[test]
    fn input_is_read_on_the_next_tick() {
        use crate::engine::clock::advance;

        for at in [199_999, 200_000, 200_001] {
            let (mut t, _) = board(CONFIG);
            advance(&mut t.board.borrow_mut(), at);
            drive(&mut t, at, pin("PJ12"), Some(false));
            let mut b = t.board.borrow_mut();
            let next = if at < 200_000 { 200_000 } else { 400_000 };
            advance(&mut b, next - 1);
            assert!(!b.halted, "early halt after edge at {at}");
            advance(&mut b, next);
            assert!(b.halted, "missed sample after edge at {at}");
        }
    }

    #[test]
    fn steady_inverted_input_is_sampled_without_edges() {
        let config =
            "[kill button]\nenable = true\npin = PJ8!\ntoggle_enable = true\nunkill_enable = false\n";
        let (t, _) = board(config);
        let mut b = t.board.borrow_mut();
        crate::engine::clock::advance(&mut b, 199_999);
        assert!(!b.halted);
        crate::engine::clock::advance(&mut b, 200_000);
        assert!(b.halted, "held kill input must halt at the first 5 Hz sample");
    }

    #[test]
    fn released_inverted_input_before_first_sample_allows_motion() {
        let (mut t, _) = board("[kill button]\nenable = true\npin = PJ8!\n");
        drive(&mut t, 0, pin("PJ8"), Some(false));
        let mut b = t.board.borrow_mut();
        crate::engine::clock::advance(&mut b, 200_000);
        assert!(!b.halted);
    }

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
        assert!(!t.board.borrow().halted);
        crate::engine::clock::advance(&mut t.board.borrow_mut(), 200_000);
        assert!(t.board.borrow().halted);
        // Released, then held for 3 s while halted: unkill fires after 11 timing ticks.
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
        assert!(!t.board.borrow().halted);
        crate::engine::clock::advance(&mut t.board.borrow_mut(), 200_000);
        assert!(t.board.borrow().halted);
        // Let the 5 Hz ticks latch the button (KillButtonDown, then KilledButtonDown) before M999.
        drive(&mut t, 500_000, pin, Some(false));
        let reply = run_line(&mut t, "M999");
        assert!(reply.contains("ok"), "{reply}");
        assert!(t.board.borrow().halted, "still latched: halted again");
        // Releasing the latch clears the halt (toggle unkill).
        drive(&mut t, 2_000_000, pin, Some(true));
        assert!(t.board.borrow().halted);
        crate::engine::clock::advance(&mut t.board.borrow_mut(), 2_200_000);
        assert!(t.board.borrow().halted);
        crate::engine::clock::advance(&mut t.board.borrow_mut(), 2_400_000);
        assert!(!t.board.borrow().halted);
    }
}
