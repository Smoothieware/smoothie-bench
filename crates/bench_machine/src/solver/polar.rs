//! Polar (spec 03 3.3.6, bench only): a radius actuator (mm), a rotary actuator (degrees) and Z. The board runs
//! `cartesian`, so G-code is in actuator space.
use super::composite::{finite, Core3};
use super::{SolverError, SolverKind};

/// Polar mapping: `θ = zero + sign · angle actuator`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolarCore {
    sign: f64,
    zero_deg: f64,
}

impl Default for PolarCore {
    fn default() -> Self {
        Self { sign: 1.0, zero_deg: 0.0 }
    }
}

impl PolarCore {
    /// The mapping of a definition (a sign of 0 counts as +1).
    #[must_use]
    pub fn new(sign: i8, zero_deg: f64) -> Self {
        Self { sign: if sign < 0 { -1.0 } else { 1.0 }, zero_deg }
    }
}

impl Core3 for PolarCore {
    fn kind(&self) -> SolverKind {
        SolverKind::Polar
    }

    fn forward(&self, [radius, angle, z]: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let (sin, cos) = (self.zero_deg + self.sign * angle).to_radians().sin_cos();
        finite([radius * cos, radius * sin, z], "non-finite radius or angle")
    }

    /// θ is in `(-180, 180]`, and 0 at the origin. [`ContinuousAngle`] unwraps a sequence.
    fn inverse(&self, [x, y, z]: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let angle = self.sign * (y.atan2(x).to_degrees() - self.zero_deg);
        finite([x.hypot(y), angle, z], "non-finite point")
    }

    fn firmware_origin(&self) -> [f64; 3] {
        [0.0; 3]
    }
}

/// Unwraps an angle sequence so that it never jumps by a turn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ContinuousAngle {
    last_deg: f64,
}

impl ContinuousAngle {
    /// Starting from `degrees`.
    #[must_use]
    pub fn new(degrees: f64) -> Self {
        Self { last_deg: degrees }
    }

    /// The equivalent of `degrees` nearest to the previous value (which it replaces).
    pub fn next(&mut self, degrees: f64) -> f64 {
        let turns = ((self.last_deg - degrees) / 360.0).round();
        self.last_deg = degrees + 360.0 * turns;
        self.last_deg
    }
}
