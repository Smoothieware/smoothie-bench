//! Stage A solvers (spec 03 section 3.3, plan 03 step 3.3): actuator coordinates to Cartesian firmware-frame
//! axis values and back: Cartesian (also five-axis), linear and custom matrices, linear delta, rotary delta,
//! Morgan SCARA and polar.
pub mod cartesian;
pub mod common;
pub mod composite;
pub mod delta;
pub mod linear_matrix;
pub mod morgan_scara;
pub mod polar;
pub mod rotary_delta;

pub use cartesian::CartesianSolver;
pub use common::{Matrix, MAX_DIM, NEAR_SINGULAR_CONDITION, SINGULAR_CONDITION};
pub use composite::{Composite, Core3};
pub use delta::DeltaCore;
pub use linear_matrix::LinearMatrixSolver;
pub use morgan_scara::MorganCore;
pub use polar::{ContinuousAngle, PolarCore};
pub use rotary_delta::RotaryDeltaCore;

use bench_config::definition::{ActuatorRole, KinematicsDefinition, LinearMatrixKinematics, PolarKinematics};
use bench_config::MachineDefinition;
use bench_types::ActuatorId;
use thiserror::Error;

/// Why a solver could not be built or evaluated.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SolverError {
    /// A slice has the wrong length.
    #[error("expected {expected} values, got {got}")]
    DimensionMismatch {
        /// Required length.
        expected: usize,
        /// Given length.
        got: usize,
    },
    /// An input value is NaN or infinite.
    #[error("non-finite value")]
    NonFinite,
    /// The matrix has no usable inverse.
    #[error("singular matrix (condition number {condition:e})")]
    Singular {
        /// Infinity-norm condition number (infinite when a pivot vanished).
        condition: f64,
    },
    /// A matrix row has the wrong length.
    #[error("matrix is not square: {rows} rows, a row of {columns} columns")]
    NotSquare {
        /// Row count.
        rows: usize,
        /// Length of the offending row.
        columns: usize,
    },
    /// More actuators than the fixed-size solver handles.
    #[error("{dim} solver inputs exceed the maximum of {max}")]
    TooLarge {
        /// Requested size.
        dim: usize,
        /// Maximum.
        max: usize,
    },
    /// The matrix names an actuator that has no motion binding.
    #[error("actuator {0} feeds the matrix but has no motion or coupled binding")]
    UnknownActuator(u8),
    /// Two solver outputs share a name.
    #[error("solver output `{0}` is produced twice")]
    DuplicateOutput(String),
    /// Inputs and outputs of a matrix differ in count.
    #[error("matrix has {inputs} inputs and {outputs} outputs")]
    ShapeMismatch {
        /// Input count.
        inputs: usize,
        /// Output count.
        outputs: usize,
    },
    /// No machine pose matches the values.
    #[error("unreachable: {0}")]
    Unreachable(&'static str),
    /// A non-linear machine lacks the actuator feeding one of its three solver inputs.
    #[error("no actuator has a coupled binding for solver input {0}")]
    MissingSolverInput(u8),
}

/// Which solver family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverKind {
    /// Identity with optional per-axis scale.
    Cartesian,
    /// `actuators = M × axes`.
    LinearMatrix,
    /// Three vertical towers.
    LinearDelta,
    /// Three rotary arms.
    RotaryDelta,
    /// Morgan dual-arm SCARA.
    MorganScara,
    /// Radius and angle.
    Polar,
}

/// Index mapping of a solver: which definition actuator feeds each input, and the name of each output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SolverLayout {
    /// Per solver input, the index into `MachineDefinition::actuators`.
    pub inputs: Vec<usize>,
    /// Per solver output, its name: an axis letter (`x`) or a matrix output joint id.
    pub outputs: Vec<String>,
}

impl SolverLayout {
    /// The output index named `name`.
    #[must_use]
    pub fn output_index(&self, name: &str) -> Option<usize> {
        self.outputs.iter().position(|o| o == name)
    }
}

/// What a solver is, for logs, the UI and tests.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverDescription {
    /// Family.
    pub kind: SolverKind,
    /// Index mapping.
    pub layout: SolverLayout,
    /// Infinity-norm condition number of the matrix (1 for the identity).
    pub condition_number: f64,
    /// Condition number above [`NEAR_SINGULAR_CONDITION`]: accepted, but precision is reduced.
    pub near_singular: bool,
}

/// Stage A solver (plan 03 step 3.3). Implementations never allocate in `forward` or `inverse`.
pub trait KinematicsSolver: Send + Sync {
    /// Actuator positions (mm or degrees, in solver input order) to Cartesian firmware-frame axis values.
    ///
    /// # Errors
    /// Wrong slice lengths or non-finite input.
    fn forward(&self, actuators: &[f64], out_axes: &mut [f64]) -> Result<(), SolverError>;
    /// Axis values to actuator positions.
    ///
    /// # Errors
    /// Wrong slice lengths or non-finite input.
    fn inverse(&self, axes: &[f64], out_actuators: &mut [f64]) -> Result<(), SolverError>;
    /// Local scale from an actuator change to an axis change near `at_actuators` (segmentation error bounds).
    fn local_scale(&self, _at_actuators: &[f64]) -> f64 {
        1.0
    }
    /// Whether the map is linear.
    fn is_linear(&self) -> bool;
    /// The actuator values the firmware assumes while its position is zero (non-linear solvers: not zero).
    fn firmware_origin(&self, out: &mut [f64]) {
        out.fill(0.0);
    }
    /// Description and index mapping.
    fn describe(&self) -> SolverDescription;
}

/// Builds the solver of a definition.
///
/// # Errors
/// A singular or malformed geometry or matrix, an unbound matrix actuator or solver input, duplicate
/// outputs or more than [`MAX_DIM`] inputs.
pub fn build_solver(def: &MachineDefinition) -> Result<Box<dyn KinematicsSolver>, SolverError> {
    match &def.kinematics {
        KinematicsDefinition::Cartesian | KinematicsDefinition::FiveAxis(_) => {
            let layout = motion_layout(def, &[], &[])?;
            let scales = vec![1.0; layout.inputs.len()];
            Ok(Box::new(CartesianSolver::new(scales, layout)?))
        }
        KinematicsDefinition::LinearMatrix(matrix) => Ok(Box::new(matrix_solver(def, matrix)?)),
        KinematicsDefinition::Custom(custom) => Ok(Box::new(matrix_solver(def, &custom.matrix)?)),
        KinematicsDefinition::Delta(g) => composite(def, DeltaCore::new(g)?),
        KinematicsDefinition::RotaryDelta(g) => composite(def, RotaryDeltaCore::new(g)?),
        KinematicsDefinition::Scara(g) => composite(def, MorganCore::new(g)?),
        KinematicsDefinition::Polar(g) => {
            polar(def, g, PolarCore::new(g.angle_direction_sign, g.angle_zero_offset_deg))
        }
    }
}

/// A non-linear core on the actuators coupled to solver inputs 0, 1 and 2 (outputs `x`, `y`, `z`), followed by
/// the other motion actuators.
fn composite<C: Core3 + 'static>(
    def: &MachineDefinition,
    core: C,
) -> Result<Box<dyn KinematicsSolver>, SolverError> {
    let mut head = Vec::with_capacity(3);
    for slot in 0..3u8 {
        let index = def
            .actuators
            .iter()
            .position(|b| matches!(b.role, ActuatorRole::Coupled { solver_input } if solver_input == slot));
        head.push(index.ok_or(SolverError::MissingSolverInput(slot))?);
    }
    on_head(def, &head, core)
}

/// Polar: the named radius and angle actuators, then the actuator moving axis `z` (or coupled to input 2).
fn polar(
    def: &MachineDefinition,
    g: &PolarKinematics,
    core: PolarCore,
) -> Result<Box<dyn KinematicsSolver>, SolverError> {
    let binding = |id: ActuatorId| binding_of(def, id).ok_or(SolverError::UnknownActuator(id.0));
    let z = def.actuators.iter().position(|b| match &b.role {
        ActuatorRole::Motion { axis } => axis.0.eq_ignore_ascii_case(&'z'),
        ActuatorRole::Coupled { solver_input } => *solver_input == 2,
        _ => false,
    });
    let head = [
        binding(g.radius_actuator)?,
        binding(g.angle_actuator)?,
        z.ok_or(SolverError::MissingSolverInput(2))?,
    ];
    on_head(def, &head, core)
}

fn on_head<C: Core3 + 'static>(
    def: &MachineDefinition,
    head: &[usize],
    core: C,
) -> Result<Box<dyn KinematicsSolver>, SolverError> {
    let names = ["x", "y", "z"].map(str::to_owned);
    let layout = motion_layout(def, head, &names)?;
    Ok(Box::new(Composite::new(core, layout)?))
}

/// The matrix block from the definition plus an identity block for every motion actuator outside the matrix.
fn matrix_solver(
    def: &MachineDefinition,
    matrix: &LinearMatrixKinematics,
) -> Result<LinearMatrixSolver, SolverError> {
    let inputs = matrix.inputs.len();
    if matrix.outputs.len() != inputs || matrix.matrix_actuator_from_joint.len() != inputs {
        return Err(SolverError::ShapeMismatch { inputs, outputs: matrix.outputs.len() });
    }
    let mut head = Vec::with_capacity(inputs);
    for actuator in &matrix.inputs {
        head.push(binding_of(def, *actuator).ok_or(SolverError::UnknownActuator(actuator.0))?);
    }
    let names: Vec<String> = matrix.outputs.iter().map(|o| o.as_str().to_owned()).collect();
    let layout = motion_layout(def, &head, &names)?;
    let mut full = Matrix::identity(layout.inputs.len())?;
    let block = Matrix::from_rows(&matrix.matrix_actuator_from_joint)?;
    for row in 0..inputs {
        for column in 0..inputs {
            full.set(row, column, block.get(row, column));
        }
    }
    LinearMatrixSolver::new(full, layout)
}

/// Index of the first motion or coupled binding of `actuator`.
fn binding_of(def: &MachineDefinition, actuator: ActuatorId) -> Option<usize> {
    def.actuators.iter().position(|b| {
        b.actuator == actuator && matches!(b.role, ActuatorRole::Motion { .. } | ActuatorRole::Coupled { .. })
    })
}

/// Layout: `head` inputs named `head_names` first, then every other `Motion` binding as a pass-through named by
/// its axis letter.
fn motion_layout(
    def: &MachineDefinition,
    head: &[usize],
    head_names: &[String],
) -> Result<SolverLayout, SolverError> {
    let mut layout = SolverLayout { inputs: head.to_vec(), outputs: head_names.to_vec() };
    for (index, binding) in def.actuators.iter().enumerate() {
        if head.contains(&index) {
            continue;
        }
        if let ActuatorRole::Motion { axis } = binding.role {
            if head.iter().any(|h| {
                def.actuators[*h].actuator == binding.actuator && def.actuators[*h].board == binding.board
            }) {
                continue;
            }
            layout.inputs.push(index);
            layout.outputs.push(axis.0.to_string());
        }
    }
    for (i, name) in layout.outputs.iter().enumerate() {
        if layout.outputs[..i].contains(name) {
            return Err(SolverError::DuplicateOutput(name.clone()));
        }
    }
    if layout.inputs.len() > MAX_DIM {
        return Err(SolverError::TooLarge { dim: layout.inputs.len(), max: MAX_DIM });
    }
    Ok(layout)
}
