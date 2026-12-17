//! Bench handshakes shared by homing and probing: the exact-mode adapter's Probe (kind 14) and Homing (kind 16)
//! records, the ProbeReady acknowledgement, and the firmware's ticker polls on simulated time.
//!
//! Protocol (as `v2_bench_probe.inc` and the staged firmware patch do it):
//! 1. Arm only when the board has announced itself and the bench supports the handshake (`support.probe_ready`
//!    or `support.homing_ready`); otherwise the move runs without a handshake.
//! 2. Arm with a fresh non-zero token (one counter for probe and homing) and drop stale acknowledgements.
//! 3. Wait until the bench acknowledges `(pin, token)` (pin 255 for homing), the board halts, or the bench stops
//!    supporting the handshake. While a cycle is armed the bench grants only short windows (lockstep), so the
//!    forced switch level arrives within one window of the crossing.
//! 4. Halted while waiting: the move is skipped. Every armed cycle is disarmed (token only) on every exit path.
use crate::channel::HomingArm;
use crate::engine::{Board, Ctx};
use std::sync::atomic::{AtomicU32, Ordering};

/// ProbeReady pin of homing acknowledgements.
pub(in crate::modules) const HOMING_PIN: u8 = 255;

static NEXT_TOKEN: AtomicU32 = AtomicU32::new(0);

fn next_token() -> u32 {
    loop {
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if token != 0 {
            return token;
        }
    }
}

/// `ceil(mm/s × 1000)`: the feed field of both arming records.
pub(in crate::modules) fn feed_um_s(mm_s: f32) -> u32 {
    (f64::from(mm_s) * 1000.0).ceil().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// What is armed.
#[derive(Debug, Clone, Copy)]
pub(in crate::modules) enum Kind {
    /// A probe move on `pin`.
    Probe {
        /// Probe input pin.
        pin: u8,
        /// Probe feed, µm/s.
        feed_um_s: u32,
    },
    /// A homing move.
    Homing(HomingArm),
}

impl Kind {
    fn ack_pin(&self) -> u8 {
        match self {
            Kind::Probe { pin, .. } => *pin,
            Kind::Homing(_) => HOMING_PIN,
        }
    }

    fn supported(&self, b: &Board) -> bool {
        b.io.started
            && match self {
                Kind::Probe { .. } => b.io.channel.support.probe_ready,
                Kind::Homing(_) => b.io.channel.support.homing_ready,
            }
    }
}

/// An armed (or unarmed, when the bench lacks the handshake) cycle.
#[derive(Debug, Clone, Copy)]
pub(in crate::modules) struct Cycle {
    kind: Kind,
    token: Option<u32>,
    /// The move may run (not halted while waiting for the acknowledgement).
    pub ready: bool,
}

/// Arms `kind` and waits for the bench's acknowledgement (or halt, or the handshake being withdrawn).
pub(in crate::modules) async fn arm(ctx: &Ctx, kind: Kind) -> Cycle {
    let token = ctx.with(|b| {
        if !kind.supported(b) {
            return None;
        }
        let token = next_token();
        b.acks.clear();
        let now = b.io.now_us;
        match kind {
            Kind::Probe { pin, feed_um_s } => b.io.channel.probe(now, pin, token, Some(feed_um_s)),
            Kind::Homing(arm) => b.io.channel.homing(now, token, Some(arm)),
        }
        Some(token)
    });
    let Some(token) = token else {
        return Cycle { kind, token: None, ready: !ctx.with(|b| b.halted) };
    };
    let ack = (kind.ack_pin(), token);
    ctx.wait_until(|b| b.halted || !kind.supported(b) || b.acks.contains(&ack)).await;
    let ready = ctx.with(|b| {
        b.acks.retain(|a| *a != ack);
        !b.halted
    });
    Cycle { kind, token: Some(token), ready }
}

/// Disarms an armed cycle (no-op when nothing was armed).
pub(in crate::modules) fn disarm(b: &mut Board, cycle: &Cycle) {
    let Some(token) = cycle.token else { return };
    let now = b.io.now_us;
    match cycle.kind {
        Kind::Probe { pin, .. } => b.io.channel.probe(now, pin, token, None),
        Kind::Homing(_) => b.io.channel.homing(now, token, None),
    }
}

/// Next tick of a `period_us` ticker after `now` (tickers run on the absolute simulated-time grid).
pub(in crate::modules) fn next_tick(now: u64, period_us: u64) -> u64 {
    (now / period_us + 1) * period_us
}

/// Waits until `done` holds or simulated time reaches `until` (the engine is told to stop exactly there).
pub(in crate::modules) async fn wait_until_or(
    ctx: &Ctx,
    until: u64,
    mut done: impl FnMut(&mut Board) -> bool,
) {
    // Only one command runs at a time, so the command deadline is ours (a stale one left by an earlier
    // command would otherwise pin the engine at a past instant).
    ctx.with(|b| b.wake_at = Some(until));
    ctx.wait_until(|b| done(b) || b.io.now_us >= until).await;
    ctx.with(|b| {
        if b.wake_at.is_some_and(|w| w == until || w <= b.io.now_us) {
            b.wake_at = None;
        }
    });
}
