//! Non-linear solvers (spec 03 3.3.3 to 3.3.6): a three-input core (towers, arms, radius and angle) and an
//! identity pass-through for every further motion actuator.
use super::common::{check_input, check_output};
use super::{KinematicsSolver, SolverDescription, SolverError, SolverKind, SolverLayout};

/// Step of the finite differences behind [`Composite::local_scale`], actuator units.
const SCALE_STEP: f64 = 1e-3;

/// The three-by-three non-linear part of a machine.
pub trait Core3: Send + Sync {
    /// Solver family.
    fn kind(&self) -> SolverKind;
    /// Actuator positions to the Cartesian point.
    ///
    /// # Errors
    /// `Unreachable` when no machine pose has these positions.
    fn forward(&self, actuators: [f64; 3]) -> Result<[f64; 3], SolverError>;
    /// Cartesian point to actuator positions.
    ///
    /// # Errors
    /// `Unreachable` when the point is out of reach.
    fn inverse(&self, point: [f64; 3]) -> Result<[f64; 3], SolverError>;
    /// The actuator positions the firmware assumes at boot: its own inverse of the origin.
    fn firmware_origin(&self) -> [f64; 3] {
        self.inverse([0.0; 3]).unwrap_or([0.0; 3])
    }
}

/// A [`Core3`] on the first three solver inputs; the others map one to one.
#[derive(Debug, Clone)]
pub struct Composite<C> {
    core: C,
    layout: SolverLayout,
    dim: usize,
}

impl<C: Core3> Composite<C> {
    /// The core alone, or with the extra inputs of `layout` (empty for stand-alone use).
    ///
    /// # Errors
    /// `DimensionMismatch` when a non-empty layout has fewer than three inputs.
    pub fn new(core: C, layout: SolverLayout) -> Result<Self, SolverError> {
        let dim = if layout.inputs.is_empty() { 3 } else { layout.inputs.len() };
        if dim < 3 {
            return Err(SolverError::DimensionMismatch { expected: 3, got: dim });
        }
        Ok(Self { core, layout, dim })
    }

    /// The non-linear part.
    pub fn core(&self) -> &C {
        &self.core
    }

    fn split(&self, input: &[f64], output: &mut [f64]) -> Result<[f64; 3], SolverError> {
        check_input(input, self.dim)?;
        check_output(output, self.dim)?;
        output[3..self.dim].copy_from_slice(&input[3..self.dim]);
        Ok([input[0], input[1], input[2]])
    }
}

impl<C: Core3> KinematicsSolver for Composite<C> {
    fn forward(&self, actuators: &[f64], out_axes: &mut [f64]) -> Result<(), SolverError> {
        let head = self.split(actuators, out_axes)?;
        out_axes[..3].copy_from_slice(&self.core.forward(head)?);
        Ok(())
    }

    fn inverse(&self, axes: &[f64], out_actuators: &mut [f64]) -> Result<(), SolverError> {
        let head = self.split(axes, out_actuators)?;
        out_actuators[..3].copy_from_slice(&self.core.inverse(head)?);
        Ok(())
    }

    fn local_scale(&self, at_actuators: &[f64]) -> f64 {
        let Some(&[a, b, c]) = at_actuators.get(..3) else { return 1.0 };
        let Ok(here) = self.core.forward([a, b, c]) else { return 1.0 };
        let mut largest: f64 = 0.0;
        for i in 0..3 {
            let mut moved = [a, b, c];
            moved[i] += SCALE_STEP;
            if let Ok(there) = self.core.forward(moved) {
                let sum: f64 = (0..3).map(|k| (there[k] - here[k]).powi(2)).sum();
                largest = largest.max(sum.sqrt() / SCALE_STEP);
            }
        }
        largest
    }

    fn is_linear(&self) -> bool {
        false
    }

    fn firmware_origin(&self, out: &mut [f64]) {
        out.fill(0.0);
        for (slot, value) in out.iter_mut().zip(self.core.firmware_origin()) {
            *slot = value;
        }
    }

    fn describe(&self) -> SolverDescription {
        SolverDescription {
            kind: self.core.kind(),
            layout: self.layout.clone(),
            condition_number: 1.0,
            near_singular: false,
        }
    }
}

/// Rejects non-finite results, which come from arguments outside a formula's domain.
pub(crate) fn finite(point: [f64; 3], reason: &'static str) -> Result<[f64; 3], SolverError> {
    if point.iter().all(|v| v.is_finite()) {
        Ok(point)
    } else {
        Err(SolverError::Unreachable(reason))
    }
}
