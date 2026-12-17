//! Feed hold as the firmware's StepTicker does it (`StepTicker.cpp`, feed hold states 1..5): the step timer
//! frequency is lowered from `F` to 1 kHz in `floor(fr·1000/acc)` steps of 1 ms, then ticking stops; a resume
//! raises it back over the same number of 1 ms steps. Slowing the timer slows every axis alike, so the path is
//! kept. Here the timer frequency is a *rate* `k = f/F` that scales block time; it is constant within each 1 ms
//! step, so pieces stay constant-acceleration.

/// Feed hold mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoldMode {
    /// Running at full rate.
    Off,
    /// Hold asked while no block runs: the ramp starts with the next block (state 1 waits for a tick).
    Requested,
    /// Rate ramp in 1 ms steps: `k = clamp(k_start + j·step)` in step `j`, `count` steps from `start_us`.
    Ramp {
        /// Start, simulated µs.
        start_us: u64,
        /// Rate in the first step.
        k_start: f64,
        /// Rate change per step.
        step: f64,
        /// Number of 1 ms steps.
        count: u32,
        /// Ramp down (holds at the end) or up (runs at the end).
        down: bool,
    },
    /// Holding: no motion.
    Held,
}

/// Feed hold state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hold {
    /// Mode.
    pub mode: HoldMode,
    /// Ramp length of the last hold, 1 ms steps (`feed_hold_count_calc`).
    pub ramp_ms: u32,
    /// Lowest rate, `1000 / F`.
    pub k_min: f64,
}

/// One ramp step, µs.
const STEP_US: u64 = 1_000;

impl Hold {
    /// No hold, for a step ticker running at `frequency` Hz.
    pub fn new(frequency: u32) -> Self {
        Self { mode: HoldMode::Off, ramp_ms: 0, k_min: (1000.0 / f64::from(frequency.max(1))).min(1.0) }
    }

    /// Hold asked or in progress (ramping down or holding), not a resume ramp.
    pub fn active(&self) -> bool {
        matches!(self.mode, HoldMode::Requested | HoldMode::Held | HoldMode::Ramp { down: true, .. })
    }

    /// Ends a ramp that is over at `now_us`.
    pub fn settle(&mut self, now_us: u64) {
        if let HoldMode::Ramp { start_us, count, down, .. } = self.mode {
            if now_us >= start_us + u64::from(count) * STEP_US {
                self.mode = if down { HoldMode::Held } else { HoldMode::Off };
            }
        }
    }

    /// Rate at `now_us` (call [`Hold::settle`] first): 1 running, 0 holding.
    pub fn rate(&self, now_us: u64) -> f64 {
        match self.mode {
            HoldMode::Off | HoldMode::Requested => 1.0,
            HoldMode::Held => 0.0,
            HoldMode::Ramp { start_us, k_start, step, .. } => {
                let j = now_us.saturating_sub(start_us) / STEP_US;
                (k_start + j as f64 * step).clamp(self.k_min, 1.0)
            }
        }
    }

    /// Next time after `now_us` at which the rate changes (`None` when it does not change by itself).
    pub fn next_change(&self, now_us: u64) -> Option<u64> {
        match self.mode {
            HoldMode::Ramp { start_us, .. } => {
                let j = now_us.saturating_sub(start_us) / STEP_US;
                Some(start_us + (j + 1) * STEP_US)
            }
            _ => None,
        }
    }

    /// State 1: starts the ramp down at `now_us` for a block running at `feed_rate` mm/s with the default
    /// `acceleration`.
    pub fn begin(&mut self, now_us: u64, feed_rate: f32, acceleration: f32) {
        let time = feed_rate * 1e3 / acceleration;
        let count = time.floor().max(0.0) as u32;
        self.ramp_ms = count;
        self.mode = if count > 0 {
            HoldMode::Ramp {
                start_us: now_us,
                k_start: 1.0,
                step: -(1.0 - self.k_min) / f64::from(count),
                count,
                down: true,
            }
        } else {
            HoldMode::Held
        };
    }

    /// States 4/5: resume at `now_us`, ramping up from the current rate over the hold's ramp length.
    pub fn release(&mut self, now_us: u64) {
        match self.mode {
            HoldMode::Requested => self.mode = HoldMode::Off,
            HoldMode::Held | HoldMode::Ramp { down: true, .. } => {
                let k = if self.mode == HoldMode::Held { self.k_min } else { self.rate(now_us) };
                self.mode = if self.ramp_ms > 0 {
                    HoldMode::Ramp {
                        start_us: now_us,
                        k_start: k,
                        step: (1.0 - self.k_min) / f64::from(self.ramp_ms),
                        count: self.ramp_ms,
                        down: false,
                    }
                } else {
                    HoldMode::Off
                };
            }
            HoldMode::Off | HoldMode::Ramp { down: false, .. } => {}
        }
    }
}
