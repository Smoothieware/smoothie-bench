//! Simulated (firmware) time.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Microseconds of firmware (simulated) time since the board booted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[must_use]
pub struct SimTime(pub u64);

impl SimTime {
    /// Time zero.
    pub const ZERO: SimTime = SimTime(0);

    /// Seconds as a floating point value, for display and physics (never for ordering).
    pub fn as_seconds(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    /// Time elapsed since `earlier`, saturating at zero when `earlier` is later.
    pub fn saturating_since(self, earlier: SimTime) -> SimDuration {
        SimDuration(self.0.saturating_sub(earlier.0))
    }

    /// This time plus `delta`, saturating at `u64::MAX`.
    pub fn plus(self, delta: SimDuration) -> SimTime {
        SimTime(self.0.saturating_add(delta.0))
    }
}

/// A span of simulated time in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[must_use]
pub struct SimDuration(pub u64);

impl SimDuration {
    /// Seconds as a floating point value.
    pub fn as_seconds(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    /// A duration of `ms` milliseconds.
    pub fn from_millis(ms: u64) -> Self {
        SimDuration(ms.saturating_mul(1000))
    }
}
