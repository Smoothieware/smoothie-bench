//! Cartesian solver (spec 03 3.3.1): each axis equals its actuator times a per-axis scale (default 1; a negative
//! scale mirrors the axis). Five-axis machines use it too, with the rotations in the tree (3.3.7).
use super::common::{check_input, check_output};
use super::{KinematicsSolver, SolverDescription, SolverError, SolverKind, SolverLayout};

/// `axis[i] = scale[i] · actuator[i]`.
#[derive(Debug, Clone, PartialEq)]
pub struct CartesianSolver {
    scales: Vec<f64>,
    layout: SolverLayout,
}

impl CartesianSolver {
    /// A solver with one scale per input; `layout` may be empty for stand-alone use.
    ///
    /// # Errors
    /// `NonFinite` for a non-finite scale, `Singular` for a zero scale, `DimensionMismatch` when a non-empty
    /// layout has another size.
    pub fn new(scales: Vec<f64>, layout: SolverLayout) -> Result<Self, SolverError> {
        if scales.iter().any(|s| !s.is_finite()) {
            return Err(SolverError::NonFinite);
        }
        if scales.iter().any(|s| s.abs() < f64::MIN_POSITIVE) {
            return Err(SolverError::Singular { condition: f64::INFINITY });
        }
        if !layout.inputs.is_empty() && layout.inputs.len() != scales.len() {
            return Err(SolverError::DimensionMismatch { expected: scales.len(), got: layout.inputs.len() });
        }
        Ok(Self { scales, layout })
    }

    /// The identity on `count` axes.
    ///
    /// # Errors
    /// Never for `count <= MAX_DIM`; kept fallible for symmetry with the other constructors.
    pub fn identity(count: usize) -> Result<Self, SolverError> {
        Self::new(vec![1.0; count], SolverLayout::default())
    }

    fn condition(&self) -> f64 {
        let max = self.scales.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
        let min = self.scales.iter().fold(f64::INFINITY, |m, s| m.min(s.abs()));
        if self.scales.is_empty() {
            1.0
        } else {
            max / min
        }
    }
}

impl KinematicsSolver for CartesianSolver {
    fn forward(&self, actuators: &[f64], out_axes: &mut [f64]) -> Result<(), SolverError> {
        check_input(actuators, self.scales.len())?;
        check_output(out_axes, self.scales.len())?;
        for ((out, a), s) in out_axes.iter_mut().zip(actuators).zip(&self.scales) {
            *out = a * s;
        }
        Ok(())
    }

    fn inverse(&self, axes: &[f64], out_actuators: &mut [f64]) -> Result<(), SolverError> {
        check_input(axes, self.scales.len())?;
        check_output(out_actuators, self.scales.len())?;
        for ((out, x), s) in out_actuators.iter_mut().zip(axes).zip(&self.scales) {
            *out = x / s;
        }
        Ok(())
    }

    fn local_scale(&self, _at_actuators: &[f64]) -> f64 {
        self.scales.iter().fold(0.0_f64, |m, s| m.max(s.abs()))
    }

    fn is_linear(&self) -> bool {
        true
    }

    fn describe(&self) -> SolverDescription {
        let condition_number = self.condition();
        SolverDescription {
            kind: SolverKind::Cartesian,
            layout: self.layout.clone(),
            condition_number,
            near_singular: condition_number > super::NEAR_SINGULAR_CONDITION,
        }
    }
}
