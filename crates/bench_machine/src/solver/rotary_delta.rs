//! Rotary delta (spec 03 3.3.4, firmware `RotaryDeltaSolution.cpp`, Trossen formulation). Actuators are arm
//! angles in degrees, arms at 0, +120 and -120 degrees about Z.
use super::composite::Core3;
use super::{SolverError, SolverKind};
use bench_config::definition::RotaryDeltaKinematics;

/// Rotary delta geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct RotaryDeltaCore {
    g: RotaryDeltaKinematics,
}

impl RotaryDeltaCore {
    /// The core of a definition.
    ///
    /// # Errors
    /// `NonFinite` or `Singular` for unusable lengths.
    pub fn new(g: &RotaryDeltaKinematics) -> Result<Self, SolverError> {
        let lengths = [g.delta_e, g.delta_f, g.delta_re, g.delta_rf];
        let rest = [g.delta_z_offset, g.delta_ee_offs, g.tool_offset, g.min_angle_deg, g.max_angle_deg];
        if !lengths.iter().chain(&rest).all(|v| v.is_finite()) {
            return Err(SolverError::NonFinite);
        }
        if lengths.iter().any(|v| *v <= 0.0) {
            return Err(SolverError::Singular { condition: f64::INFINITY });
        }
        Ok(Self { g: g.clone() })
    }
}

impl Core3 for RotaryDeltaCore {
    fn kind(&self) -> SolverKind {
        SolverKind::RotaryDelta
    }

    fn forward(&self, actuators: [f64; 3]) -> Result<[f64; 3], SolverError> {
        if !actuators.iter().all(|a| (self.g.min_angle_deg..=self.g.max_angle_deg).contains(a)) {
            return Err(SolverError::Unreachable("an arm angle is outside min_angle..max_angle"));
        }
        self.g
            .effector_position(actuators)
            .ok_or(SolverError::Unreachable("no effector position has these arm angles"))
    }

    fn inverse(&self, point: [f64; 3]) -> Result<[f64; 3], SolverError> {
        self.g.arm_angles(point).ok_or(SolverError::Unreachable("an arm cannot reach the point"))
    }
}
