//! Flow and bead model (spec 05 5.5.2, spec 04 4.10.6, plan 05 PR-10).
//!
//! A feeding segment deposits the filament volume `V = fed * filament_area * flow_multiplier` along its path
//! as a bead whose cross-section is a stadium of height `h` (the layer height) and width `w`:
//! `A = V / L = h (w - h) + pi h^2 / 4`, so `w = A / h + h (1 - pi / 4)`. The bead is a solid of revolution
//! about the vertical through the nozzle (`ToolProfile::bead`) stamped along the path.
//!
//! Retraction: a backward feed is remembered (`retract_debt_mm`, at most `max_retraction_mm`); a later
//! forward feed repays it before depositing (the prime refills the melt zone).
use bench_workpiece::tool_profile::ToolProfile;
use std::collections::BTreeMap;

/// Widths and heights are quantized to this step for the profile cache, mm (spec 04 4.10.6).
pub const PROFILE_QUANTUM_MM: f64 = 0.005;

/// One bead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeadParams {
    /// Width, mm.
    pub width_mm: f64,
    /// Height, mm.
    pub height_mm: f64,
    /// The width was clamped; the fraction of the volume placed (1 when not clamped).
    pub placed_fraction: f64,
    /// The width the flow asked for, mm.
    pub wanted_width_mm: f64,
}

/// Bead of `volume_mm3` along `path_mm` at height `height_mm`, its width clamped to
/// `[min_factor, max_factor] * nozzle`. `None` for a zero path, volume or height.
#[must_use]
pub fn bead_params(
    volume_mm3: f64,
    path_mm: f64,
    height_mm: f64,
    nozzle_mm: f64,
    (min_factor, max_factor): (f64, f64),
) -> Option<BeadParams> {
    if path_mm <= 0.0 || volume_mm3 <= 0.0 || height_mm <= 0.0 {
        return None;
    }
    let h = height_mm;
    let area = volume_mm3 / path_mm;
    let wanted = area / h + h * (1.0 - std::f64::consts::FRAC_PI_4);
    let width = wanted.clamp((min_factor * nozzle_mm).max(h), (max_factor * nozzle_mm).max(h));
    let placed_area = stadium_area(width, h);
    let placed_fraction = if (width - wanted).abs() < 1e-12 { 1.0 } else { (placed_area / area).min(1.0) };
    Some(BeadParams { width_mm: width, height_mm: h, placed_fraction, wanted_width_mm: wanted })
}

/// Cross-section of a stadium bead of width `w >= h` and height `h`, mm².
#[must_use]
pub fn stadium_area(w: f64, h: f64) -> f64 {
    h * (w - h) + std::f64::consts::PI * h * h / 4.0
}

/// Filament feed bookkeeping of one segment.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Feed {
    /// Filament that becomes a deposit, mm (after repaying retraction).
    pub deposit_mm: f64,
    /// Filament that refilled the nozzle after a retraction, mm.
    pub primed_mm: f64,
    /// Filament pulled back, mm.
    pub retracted_mm: f64,
}

/// Retraction state.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Retraction {
    /// Retracted filament not yet primed, mm.
    pub debt_mm: f64,
    /// Retractions seen.
    pub retracts: u64,
}

impl Retraction {
    /// Splits a signed feed `delta_mm` into deposit, prime and retraction (`max_mm` bounds the debt).
    pub fn feed(&mut self, delta_mm: f64, max_mm: f64) -> Feed {
        if delta_mm < 0.0 {
            if self.debt_mm <= 0.0 {
                self.retracts += 1;
            }
            self.debt_mm = (self.debt_mm - delta_mm).min(max_mm);
            return Feed { retracted_mm: -delta_mm, ..Feed::default() };
        }
        let primed = delta_mm.min(self.debt_mm);
        self.debt_mm -= primed;
        Feed { deposit_mm: delta_mm - primed, primed_mm: primed, retracted_mm: 0.0 }
    }
}

/// Bead profiles by quantized `(w, h)`.
#[derive(Debug, Default)]
pub struct ProfileCache {
    profiles: BTreeMap<(u32, u32), ToolProfile>,
}

impl ProfileCache {
    /// The bead profile for `(w, h)` rounded to [`PROFILE_QUANTUM_MM`], with its rounded `(w, h)`.
    pub fn bead(&mut self, width_mm: f64, height_mm: f64) -> (ToolProfile, f64, f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let q = |v: f64| (v / PROFILE_QUANTUM_MM).round().max(1.0) as u32;
        let key = (q(width_mm), q(height_mm));
        let (w, h) = (f64::from(key.0) * PROFILE_QUANTUM_MM, f64::from(key.1) * PROFILE_QUANTUM_MM);
        let profile = self.profiles.entry(key).or_insert_with(|| ToolProfile::bead(w.max(h), h)).clone();
        if self.profiles.len() > 4096 {
            self.profiles.clear();
        }
        (profile, w.max(h), h)
    }
}
