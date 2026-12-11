//! Temperature gating of extrusion on the temperatures the firmware reports (spec 05 5.5.3, plan 05 PR-09).
//!
//! The bench has no heater model: the hot-end temperature is the firmware's own thermal model, reported in
//! `Temp` records and carried by every motion segment (`ToolMotionSegment::hotend_c`). This gate turns the
//! latest reading into a verdict for one feeding segment:
//!
//! - below `min_extrude_c`: the filament is consumed and nothing is deposited (`FDM_COLD_EXTRUSION`), and
//!   `FDM_FILAMENT_GRIND` once the cold feed has lasted 2 s of simulated time;
//! - between the minimum and the low end of the recommended range: deposited with the width reduced by
//!   `f = clamp((T - Tmin) / (Trec_low - Tmin), 0.3, 1)` (`FDM_TEMP_LOW`);
//! - above the nozzle's maximum: `FDM_OVERTEMP` (deposited);
//! - no reading yet in this board generation: deposited as if hot, `FDM_TEMP_UNKNOWN` once per generation;
//! - an extruder without a heater: not gated.
use crate::warnings::{FDM_COLD_EXTRUSION, FDM_FILAMENT_GRIND, FDM_OVERTEMP, FDM_TEMP_LOW, FDM_TEMP_UNKNOWN};
use bench_types::SimTime;

/// Cold feed lasting this long grinds the filament, µs.
pub const GRIND_AFTER_US: u64 = 2_000_000;

/// What a feeding segment may do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GateVerdict {
    /// Deposit; the width is multiplied by the factor (1 when hot enough).
    Deposit(f64),
    /// Consume the filament, deposit nothing.
    ColdNoDeposit,
    /// No reading yet: deposit as if hot.
    Unknown,
    /// No heater: not gated.
    Ungated,
}

/// Temperature limits of one extruder and its filament.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ThermalGate {
    /// Cold-extrusion limit, °C.
    pub min_extrude_c: f64,
    /// Low end of the recommended range, °C.
    pub recommended_min_c: f64,
    /// Nozzle maximum, °C.
    pub max_c: f64,
    /// Start of the current cold feed.
    pub cold_feed_since: Option<SimTime>,
    /// `FDM_TEMP_UNKNOWN` was raised in this board generation.
    pub unknown_reported: bool,
}

impl ThermalGate {
    /// A gate with the given limits.
    #[must_use]
    pub fn new(min_extrude_c: f64, recommended_min_c: f64, max_c: f64) -> Self {
        Self {
            min_extrude_c,
            recommended_min_c: recommended_min_c.max(min_extrude_c),
            max_c,
            cold_feed_since: None,
            unknown_reported: false,
        }
    }

    /// The verdict for a forward feed from `t0` to `t1` at the reported temperature (`None` before the first
    /// reading), and the codes to raise (each with its message).
    pub fn verdict(
        &mut self,
        reported_c: Option<f64>,
        has_heater: bool,
        t0: SimTime,
        t1: SimTime,
    ) -> (GateVerdict, Vec<(&'static str, String)>) {
        let mut codes = Vec::new();
        if !has_heater {
            self.cold_feed_since = None;
            return (GateVerdict::Ungated, codes);
        }
        let Some(t) = reported_c else {
            self.cold_feed_since = None;
            if !self.unknown_reported {
                self.unknown_reported = true;
                codes.push((
                    FDM_TEMP_UNKNOWN,
                    "filament fed before the firmware reported a hot-end temperature; deposited as if hot"
                        .into(),
                ));
            }
            return (GateVerdict::Unknown, codes);
        };
        if t > self.max_c {
            codes.push((
                FDM_OVERTEMP,
                format!("hot end at {t:.1} °C, above its {:.0} °C maximum", self.max_c),
            ));
        }
        if t < self.min_extrude_c {
            let since = *self.cold_feed_since.get_or_insert(t0);
            codes.push((
                FDM_COLD_EXTRUSION,
                format!(
                    "filament fed at {t:.1} °C, below the {:.0} °C extrusion minimum",
                    self.min_extrude_c
                ),
            ));
            let cold_us = t1.0.saturating_sub(since.0);
            if cold_us > GRIND_AFTER_US {
                #[allow(clippy::cast_precision_loss)]
                let seconds = cold_us as f64 * 1e-6;
                codes.push((
                    FDM_FILAMENT_GRIND,
                    format!("cold feed for {seconds:.1} s: the drive grinds the filament"),
                ));
            }
            return (GateVerdict::ColdNoDeposit, codes);
        }
        self.cold_feed_since = None;
        if t < self.recommended_min_c {
            let factor =
                ((t - self.min_extrude_c) / (self.recommended_min_c - self.min_extrude_c)).clamp(0.3, 1.0);
            codes.push((
                FDM_TEMP_LOW,
                format!(
                    "hot end at {t:.1} °C, below the recommended {:.0} °C: flow reduced to {:.0}%",
                    self.recommended_min_c,
                    factor * 100.0
                ),
            ));
            return (GateVerdict::Deposit(factor), codes);
        }
        (GateVerdict::Deposit(1.0), codes)
    }

    /// A new board generation: the next unknown reading is reported again.
    pub fn on_reset(&mut self) {
        self.unknown_reported = false;
        self.cold_feed_since = None;
    }

    /// Feed stopped: a later cold feed starts a new grind timer.
    pub fn feed_stopped(&mut self) {
        self.cold_feed_since = None;
    }
}
