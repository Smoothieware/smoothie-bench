//! Morgan dual-arm SCARA (spec 03 3.3.5, firmware `MorganSCARASolution.cpp`). Alpha is the absolute angle of arm
//! 1 and beta the absolute angle of arm 2, degrees; gamma is Z. The firmware's asymmetric offsets and its
//! `2 L1²` denominator are copied as they are, so for unequal arms the inverse is not the exact inverse.
use super::composite::{finite, Core3};
use super::{SolverError, SolverKind};
use bench_config::definition::ScaraKinematics;

/// Morgan SCARA geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct MorganCore {
    g: ScaraKinematics,
}

impl MorganCore {
    /// The core of a definition.
    ///
    /// # Errors
    /// `NonFinite` or `Singular` for unusable lengths or scaling.
    pub fn new(g: &ScaraKinematics) -> Result<Self, SolverError> {
        let values = [g.arm1_length, g.arm2_length, g.scaling[0], g.scaling[1]];
        if !values.iter().chain(&g.offset).chain(&g.undefined_limits).all(|v| v.is_finite()) {
            return Err(SolverError::NonFinite);
        }
        if values.iter().any(|v| *v <= 0.0) || g.undefined_limits.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(SolverError::Singular { condition: f64::INFINITY });
        }
        Ok(Self { g: g.clone() })
    }

    /// `cos ψ` before clamping, and the point in tower coordinates.
    fn elbow(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let g = &self.g;
        let px = (x - g.offset[0]) * g.scaling[0];
        let py = y * g.scaling[1] - g.offset[1];
        let (l1, l2) = (g.arm1_length, g.arm2_length);
        ((px * px + py * py - l1 * l1 - l2 * l2) / (2.0 * l1 * l1), px, py)
    }

    /// Whether the firmware would clamp the elbow for this point (it then moves to another point).
    #[must_use]
    pub fn is_clamped(&self, x: f64, y: f64) -> bool {
        let [min, max] = self.g.undefined_limits;
        !(-min..=max).contains(&self.elbow(x, y).0)
    }
}

impl Core3 for MorganCore {
    fn kind(&self) -> SolverKind {
        SolverKind::MorganScara
    }

    fn forward(&self, actuators: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let g = &self.g;
        let (alpha, beta) = (actuators[0].to_radians(), actuators[1].to_radians());
        let x = (alpha.cos() * g.arm1_length + beta.cos() * g.arm2_length) / g.scaling[0] + g.offset[0];
        let y = (alpha.sin() * g.arm1_length + beta.sin() * g.arm2_length + g.offset[1]) / g.scaling[1];
        finite([x, y, actuators[2]], "non-finite arm angles")
    }

    fn inverse(&self, point: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let [min, max] = self.g.undefined_limits;
        let (c2, px, py) = self.elbow(point[0], point[1]);
        let c2 = c2.clamp(-min, max);
        let s2 = (1.0 - c2 * c2).sqrt();
        let k1 = self.g.arm1_length + self.g.arm2_length * c2;
        let k2 = self.g.arm2_length * s2;
        let theta = -(px.atan2(py) - k1.atan2(k2));
        let psi = s2.atan2(c2);
        finite([theta.to_degrees(), (theta + psi).to_degrees(), point[2]], "non-finite point")
    }
}
