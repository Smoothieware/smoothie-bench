//! Linear matrix solver (spec 03 3.3.2): `actuators = M × axes`, `axes = M⁻¹ × actuators`. CoreXY and H-bot use
//! `alpha = X + Y`, `beta = X − Y`; CoreXZ `alpha = xr·X + zr·Z`, `beta = xr·X − zr·Z` (firmware
//! `HBotSolution.cpp`, `CoreXZSolution.cpp`). `M⁻¹` is computed once at construction.
use super::common::{check_input, check_output, Matrix, NEAR_SINGULAR_CONDITION};
use super::{KinematicsSolver, SolverDescription, SolverError, SolverKind, SolverLayout};

/// A linear coupling of up to eight actuators.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearMatrixSolver {
    actuator_from_axis: Matrix,
    axis_from_actuator: Matrix,
    condition: f64,
    layout: SolverLayout,
}

impl LinearMatrixSolver {
    /// A solver for `M` (rows = actuators, columns = axes); `layout` may be empty for stand-alone use.
    ///
    /// # Errors
    /// `Singular` when the condition number exceeds 1e9; `DimensionMismatch` when a non-empty layout has another
    /// size.
    pub fn new(actuator_from_axis: Matrix, layout: SolverLayout) -> Result<Self, SolverError> {
        let dim = actuator_from_axis.dim();
        if !layout.inputs.is_empty() && layout.inputs.len() != dim {
            return Err(SolverError::DimensionMismatch { expected: dim, got: layout.inputs.len() });
        }
        let axis_from_actuator = actuator_from_axis.inverse()?;
        let condition = actuator_from_axis.condition_with(&axis_from_actuator);
        Ok(Self { actuator_from_axis, axis_from_actuator, condition, layout })
    }

    /// A solver from rows of `M`.
    ///
    /// # Errors
    /// As [`Matrix::from_rows`] and [`LinearMatrixSolver::new`].
    pub fn from_rows(rows: &[Vec<f64>]) -> Result<Self, SolverError> {
        Self::new(Matrix::from_rows(rows)?, SolverLayout::default())
    }

    /// CoreXY / H-bot on (X, Y, Z): `alpha = X + Y`, `beta = X − Y`, `gamma = Z`.
    ///
    /// # Errors
    /// Never in practice (the matrix is well conditioned).
    pub fn corexy() -> Result<Self, SolverError> {
        Self::from_rows(&[vec![1.0, 1.0, 0.0], vec![1.0, -1.0, 0.0], vec![0.0, 0.0, 1.0]])
    }

    /// CoreXZ on (X, Y, Z) with reductions: `alpha = xr·X + zr·Z`, `beta = xr·X − zr·Z`, `gamma = Y`.
    ///
    /// # Errors
    /// `Singular` when a reduction is zero.
    pub fn corexz(x_reduction: f64, z_reduction: f64) -> Result<Self, SolverError> {
        Self::from_rows(&[
            vec![x_reduction, 0.0, z_reduction],
            vec![x_reduction, 0.0, -z_reduction],
            vec![0.0, 1.0, 0.0],
        ])
    }

    /// The dimension.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.actuator_from_axis.dim()
    }
}

impl KinematicsSolver for LinearMatrixSolver {
    fn forward(&self, actuators: &[f64], out_axes: &mut [f64]) -> Result<(), SolverError> {
        check_input(actuators, self.dim())?;
        check_output(out_axes, self.dim())?;
        self.axis_from_actuator.mul_vec(actuators, out_axes);
        Ok(())
    }

    fn inverse(&self, axes: &[f64], out_actuators: &mut [f64]) -> Result<(), SolverError> {
        check_input(axes, self.dim())?;
        check_output(out_actuators, self.dim())?;
        self.actuator_from_axis.mul_vec(axes, out_actuators);
        Ok(())
    }

    fn local_scale(&self, _at_actuators: &[f64]) -> f64 {
        self.axis_from_actuator.norm_inf()
    }

    fn is_linear(&self) -> bool {
        true
    }

    fn describe(&self) -> SolverDescription {
        SolverDescription {
            kind: SolverKind::LinearMatrix,
            layout: self.layout.clone(),
            condition_number: self.condition,
            near_singular: self.condition > NEAR_SINGULAR_CONDITION,
        }
    }
}
