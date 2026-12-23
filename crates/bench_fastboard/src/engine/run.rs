//! The engine loop: one actor on simulated time, on a single-threaded runtime.
//!
//! Each turn: apply bench controls, take console bytes, let the command coroutine run until it waits again
//! ("settle"), then advance simulated time to the next point where anything can change, bounded by the bench's
//! grant (paced) or by the wall clock (alone). When time cannot advance, flush records, report pace and sleep
//! on the sockets.
use super::{clock, console, controls, dispatch, setup, status, Board, Ctx};
use crate::net::NetEvent;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Notify};

/// Steps of simulated time between cooperative yields.
const YIELD_EVERY: u32 = 64;

/// An idle board (no motion) that has caught up with its grant takes a new grant that adds less than this only
/// after waiting [`IDLE_WAIT`]: the bench gives a waiting board every increase of its playback clock at once (a few
/// microseconds per turn), and a board that answered each one with a pace report made a ping-pong of about 25 000
/// rounds per second while it sat idle (the firmware's 1 ms tick avoids this). About 100 rounds per second
/// instead; time shown at most 10 ms late. The wait happens once per catch-up, never between the steps that use a
/// grant: waiting before each timer step slowed a booting board to a tenth of real time.
const IDLE_STEP_US: u64 = 10_000;
/// Longest wall-clock wait for a small grant to grow (it also bounds the wait for a grant that stops at an exact
/// override deadline, which does not grow).
const IDLE_WAIT: Duration = Duration::from_millis(10);

/// Runs the board until the bench closes the record channel (or forever when unpaced and alone).
pub async fn run(options: setup::Options) -> Result<(), String> {
    let socket = setup::bench_socket(&options).map_err(|e| format!("bench socket: {e}"))?;
    let mut board = setup::build_board(&options, socket)?;
    setup::announce(&mut board);
    let board = Rc::new(RefCell::new(board));
    let wake = Rc::new(Notify::new());
    let ctx = Ctx::new(board.clone(), wake.clone());
    let (events_tx, mut events) = mpsc::unbounded_channel::<NetEvent>();
    let listeners = options.listeners().map_err(|e| format!("listen: {e}"))?;
    let sd_root = std::env::current_dir().map_err(|e| e.to_string())?;
    crate::net::spawn_servers(listeners, sd_root, events_tx);
    let command_ctx = ctx.clone();
    let command = tokio::task::spawn_local(async move {
        setup::boot_commands(&command_ctx).await;
        dispatch::command_loop(command_ctx).await;
    });
    let socket = board.borrow().io.channel.socket();
    let started = Instant::now();
    let mut steps = 0u32;
    let mut caught_up_at = Instant::now().checked_sub(IDLE_WAIT).unwrap_or_else(Instant::now);
    loop {
        // Bench controls.
        let received = board.borrow().io.channel.receive_now();
        match received {
            Ok(list) => {
                let mut b = board.borrow_mut();
                let mut batch = std::mem::take(&mut b.deferred_controls);
                batch.extend(list);
                if !batch.is_empty() {
                    b.deferred_controls = controls::apply(&mut b, batch);
                }
                if std::mem::take(&mut b.hello_pending) {
                    let now = b.io.now_us;
                    let parts = clock::state_parts(&b);
                    b.io.channel.hello(now, &parts);
                }
            }
            Err(_) if options.bench_fd.is_some() => {
                command.abort();
                return Ok(());
            }
            Err(_) => {}
        }
        // Console bytes.
        while let Ok(event) = events.try_recv() {
            console::on_net_event(&mut board.borrow_mut(), event);
        }
        settle(&board, &wake, &command).await;
        status::answer_queries(&mut board.borrow_mut());
        controls::report_reads(&mut board.borrow_mut());
        let limit = time_limit(&board.borrow(), &options, started);
        let can_advance = {
            let b = board.borrow();
            b.io.now_us < limit && !b.io.channel.is_blocked()
        };
        if can_advance && options.pace && waits_for_a_bigger_grant(&board.borrow(), limit, caught_up_at) {
            {
                // Send what is queued first: a grant that keeps growing a little can keep the loop away from the
                // flush below for seconds (a restarted board's announcement waited 9 s).
                let mut b = board.borrow_mut();
                let now = b.io.now_us;
                b.io.channel.try_flush();
                b.io.channel.report_pace(now, false);
                b.io.channel.try_flush();
            }
            let wait = IDLE_WAIT.saturating_sub(caught_up_at.elapsed());
            tokio::select! {
                event = events.recv() => {
                    if let Some(event) = event {
                        console::on_net_event(&mut board.borrow_mut(), event);
                    }
                }
                () = tokio::time::sleep(wait) => {}
            }
            continue;
        }
        if can_advance {
            {
                let mut b = board.borrow_mut();
                let stop = clock::next_stop(&b, limit);
                clock::advance(&mut b, stop);
                if b.io.now_us >= limit {
                    caught_up_at = Instant::now();
                }
                if b.io.channel.pending_bytes() >= crate::channel::FLUSH_BYTES {
                    b.io.channel.try_flush();
                }
            }
            steps += 1;
            if steps.is_multiple_of(YIELD_EVERY) {
                tokio::task::yield_now().await;
            }
            continue;
        }
        let blocked = {
            let mut b = board.borrow_mut();
            b.io.channel.try_flush();
            let now = b.io.now_us;
            b.io.channel.report_pace(now, false);
            b.io.channel.try_flush();
            b.io.channel.is_blocked()
        };
        let idle_sleep = if options.pace { Duration::from_millis(50) } else { Duration::from_millis(1) };
        tokio::select! {
            // Alone, the peer is closed and the socket is always readable (end of file): do not wait on it.
            result = socket.readable(), if options.bench_fd.is_some() => { let _ = result; }
            event = events.recv() => {
                if let Some(event) = event {
                    console::on_net_event(&mut board.borrow_mut(), event);
                }
            }
            result = socket.writable(), if blocked => { let _ = result; }
            () = tokio::time::sleep(idle_sleep) => {}
        }
    }
}

/// An idle board whose grant is less than [`IDLE_STEP_US`] ahead, and that caught up with its previous grant less
/// than [`IDLE_WAIT`] ago. Never while a homing or probe cycle is armed: the bench then grants short lockstep
/// windows on purpose, and waiting on each one tripled the time to home.
fn waits_for_a_bigger_grant(b: &Board, limit: u64, caught_up_at: Instant) -> bool {
    let now = b.io.now_us;
    limit.saturating_sub(now) < IDLE_STEP_US
        && caught_up_at.elapsed() < IDLE_WAIT
        && b.motion.next_change_us(now).is_none()
        && b.inbox.is_empty()
        && !b.io.channel.is_armed()
}

/// How far simulated time may go now: the bench's grant, or the wall clock when unpaced.
fn time_limit(b: &Board, options: &setup::Options, started: Instant) -> u64 {
    if options.pace {
        b.io.channel.pace_limit()
    } else {
        u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

/// Lets the command coroutine run until it waits again (or finishes).
async fn settle(board: &Rc<RefCell<Board>>, wake: &Notify, command: &tokio::task::JoinHandle<()>) {
    board.borrow_mut().cmd_waiting = false;
    wake.notify_one();
    loop {
        tokio::task::yield_now().await;
        if board.borrow().cmd_waiting || command.is_finished() {
            return;
        }
    }
}
