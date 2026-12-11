//! Filament spool (spec 05 5.5.4 and 5.11, plan 05 PR-11): the length left, the low notice at 10 percent and
//! the runout point. Every consuming segment returns the crossing time as a [`FilamentRemaining`] fact; the
//! simulator turns it into the machine's `FilamentRunout` input when the definition has one (the process writes
//! no input).
use crate::warnings::{FDM_FILAMENT_LOW, FDM_FILAMENT_RUNOUT};
use bench_types::SimTime;
use serde::Serialize;

/// Spool state.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct SpoolModel {
    /// Length when full (or when last replaced), mm.
    pub initial_mm: f64,
    /// Length left, mm.
    pub remaining_mm: f64,
    /// Runout sensor trigger point, mm left.
    pub runout_mm: f64,
    /// Filament diameter, mm.
    pub diameter_mm: f64,
    /// Material name.
    pub material: String,
    /// Density, g/cm³.
    pub density_g_cm3: f64,
    #[serde(skip)]
    low_reported: bool,
    #[serde(skip)]
    runout_reported: bool,
}

/// The spool fact of one consuming segment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FilamentRemaining {
    /// Extruder peripheral id.
    pub extruder: String,
    /// Length left after the segment, mm.
    pub remaining_mm: f64,
    /// Runout trigger point, mm.
    pub runout_mm: f64,
    /// When the length crossed the runout point in this segment, else the segment end.
    pub at: SimTime,
}

impl SpoolModel {
    /// Which of the once-only reports were made (low, runout).
    pub(super) fn latches(&self) -> (bool, bool) {
        (self.low_reported, self.runout_reported)
    }

    pub(super) fn set_latches(&mut self, (low, runout): (bool, bool)) {
        self.low_reported = low;
        self.runout_reported = runout;
    }

    /// A full spool.
    #[must_use]
    pub fn new(length_mm: f64, runout_mm: f64, diameter_mm: f64, material: &str, density_g_cm3: f64) -> Self {
        Self {
            initial_mm: length_mm.max(0.0),
            remaining_mm: length_mm.max(0.0),
            runout_mm: runout_mm.max(0.0),
            diameter_mm,
            material: material.to_owned(),
            density_g_cm3,
            low_reported: false,
            runout_reported: false,
        }
    }

    /// Whether filament is left above the runout point.
    #[must_use]
    pub fn has_filament(&self) -> bool {
        self.remaining_mm > self.runout_mm
    }

    /// Filament mass left, g.
    #[must_use]
    pub fn remaining_g(&self) -> f64 {
        let r = self.diameter_mm / 2.0;
        self.remaining_mm * std::f64::consts::PI * r * r * self.density_g_cm3 * 1e-3
    }

    /// Consumes a signed feed over `[t0, t1]` (a retraction puts filament back, never above the full length).
    /// Returns the crossing time of the runout point (linear in time over the segment) and the codes raised.
    pub fn consume(
        &mut self,
        delta_mm: f64,
        t0: SimTime,
        t1: SimTime,
    ) -> (SimTime, Vec<(&'static str, String)>) {
        let before = self.remaining_mm;
        self.remaining_mm = (self.remaining_mm - delta_mm).clamp(0.0, self.initial_mm);
        let mut codes = Vec::new();
        let mut at = t1;
        if before > self.runout_mm && self.remaining_mm <= self.runout_mm && delta_mm > 0.0 {
            let u = ((before - self.runout_mm) / delta_mm).clamp(0.0, 1.0);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
            let dt = ((t1.0.saturating_sub(t0.0)) as f64 * u).round() as u64;
            at = SimTime(t0.0 + dt);
        }
        if self.remaining_mm <= 0.1 * self.initial_mm && !self.low_reported && self.initial_mm > 0.0 {
            self.low_reported = true;
            codes.push((
                FDM_FILAMENT_LOW,
                format!("{:.0} mm of filament left (below 10%)", self.remaining_mm),
            ));
        }
        if self.has_filament() {
            self.runout_reported = false;
        } else if !self.runout_reported {
            self.runout_reported = true;
            codes.push((FDM_FILAMENT_RUNOUT, format!("filament ran out ({:.0} mm left)", self.remaining_mm)));
        }
        (at, codes)
    }

    /// A new spool of `length_mm` (API spool replacement).
    pub fn replace(&mut self, length_mm: f64) {
        self.initial_mm = length_mm.max(0.0);
        self.remaining_mm = self.initial_mm;
        self.low_reported = false;
        self.runout_reported = false;
    }
}
