//! The command coroutine's view of the board: borrow helpers, waits on simulated time and the reply stream.
//!
//! Exactly one command runs at a time (the firmware's command thread). A command that must wait (queue full,
//! `wait_for_idle`, dwell, heating, homing) awaits [`Ctx::wait_until`]; the engine loop then advances simulated
//! time and re-checks the condition after every step. Nothing else in the engine awaits, so the engine always
//! knows whether the command side is settled.
use super::Board;
use crate::net::ConsoleOutput;
use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use tokio::sync::Notify;

/// Handle shared by the command coroutine and its helpers.
#[derive(Clone)]
pub struct Ctx {
    board: Rc<RefCell<Board>>,
    wake: Rc<Notify>,
}

impl Ctx {
    /// Wraps the shared board.
    pub fn new(board: Rc<RefCell<Board>>, wake: Rc<Notify>) -> Self {
        Self { board, wake }
    }

    /// Mutable access for a synchronous step (never held across an await).
    pub fn board(&self) -> RefMut<'_, Board> {
        self.board.borrow_mut()
    }

    /// Runs `f` on the board.
    pub fn with<R>(&self, f: impl FnOnce(&mut Board) -> R) -> R {
        f(&mut self.board.borrow_mut())
    }

    /// Waits until `cond` holds (checked now and after every engine step).
    pub async fn wait_until(&self, mut cond: impl FnMut(&mut Board) -> bool) {
        loop {
            {
                let mut board = self.board.borrow_mut();
                if cond(&mut board) {
                    board.cmd_waiting = false;
                    return;
                }
                board.cmd_waiting = true;
            }
            self.wake.notified().await;
        }
    }

    /// `Conveyor::wait_for_idle`: lets the queue start and waits until it is empty and nothing moves (or halt).
    pub async fn wait_idle(&self) {
        self.with(|b| b.motion.force_start());
        self.wait_until(|b| b.halted || b.motion.is_idle()).await;
    }

    /// Waits until every computed milestone is in the planner queue (the firmware's stall in `append_block`).
    pub async fn wait_queue_room(&self) {
        self.wait_until(|b| b.halted || b.motion.pending_milestones() == 0).await;
    }

    /// Sleeps `us` of simulated time (returns early on halt when `abort_on_halt`).
    pub async fn sleep_us(&self, us: u64, abort_on_halt: bool) {
        let until = self.with(|b| {
            let until = b.io.now_us.saturating_add(us);
            b.wake_at = Some(b.wake_at.map_or(until, |w| w.min(until)));
            until
        });
        self.wait_until(|b| b.io.now_us >= until || (abort_on_halt && b.halted)).await;
        self.with(|b| {
            // Also clear our own wake time when a halt cut the wait short, or the engine would stop at it.
            if b.wake_at.is_some_and(|w| w <= b.io.now_us || w == until) {
                b.wake_at = None;
            }
        });
    }
}

/// Where a command's output goes.
#[derive(Debug, Clone)]
pub enum Sink {
    /// A network console.
    Console(ConsoleOutput),
    /// Discarded (SD player lines, `nullos`).
    Null,
    /// Collected (M500 into `config-override`).
    Capture(String),
}

/// One command's output stream with the firmware's `OutputStream` flags.
#[derive(Debug, Clone)]
pub struct Reply {
    /// Destination.
    pub sink: Sink,
    /// `set_prepend_ok`: output is buffered and sent as `ok <text>`.
    pub prepend_ok: bool,
    /// `set_append_nl`.
    pub append_nl: bool,
    /// `set_no_response`: no trailing `ok`.
    pub no_response: bool,
    buffered: String,
}

impl Reply {
    /// A reply to `sink`.
    pub fn new(sink: Sink) -> Self {
        Self { sink, prepend_ok: false, append_nl: false, no_response: false, buffered: String::new() }
    }

    /// One `printf` (one WebSocket frame), or buffered while `prepend_ok`.
    pub fn print(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref();
        if text.is_empty() {
            return;
        }
        if self.prepend_ok {
            self.buffered.push_str(text);
            return;
        }
        self.raw(text);
    }

    /// Sends text bypassing the prepend buffer.
    pub fn raw(&mut self, text: &str) {
        match &mut self.sink {
            Sink::Console(out) => out.send(text.as_bytes().to_vec()),
            Sink::Null => {}
            Sink::Capture(collected) => collected.push_str(text),
        }
    }

    /// `ok\n` at the end of a dispatch (honours prepend-ok, append-nl and no-response; resets the flags).
    pub fn finish(&mut self, need_ok: bool) {
        if self.prepend_ok {
            self.raw("ok ");
            let text = std::mem::take(&mut self.buffered);
            self.raw(&text);
            if self.append_nl {
                self.raw("\n");
            }
        } else {
            if self.append_nl {
                self.raw("\n");
            }
            if need_ok && !self.no_response {
                self.raw("ok\n");
            }
        }
        self.clear_flags();
    }

    /// Clears the per-dispatch flags (and drops buffered prepend text).
    pub fn clear_flags(&mut self) {
        self.prepend_ok = false;
        self.append_nl = false;
        self.no_response = false;
        self.buffered.clear();
    }

    /// The reply goes nowhere.
    pub fn is_null(&self) -> bool {
        matches!(self.sink, Sink::Null)
    }

    /// Text collected by a capture sink.
    pub fn captured(&self) -> Option<&str> {
        match &self.sink {
            Sink::Capture(text) => Some(text),
            _ => None,
        }
    }
}
