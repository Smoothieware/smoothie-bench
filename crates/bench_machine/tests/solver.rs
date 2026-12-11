//! Stage A solver tests (plan 03 step 3.3): Cartesian scales and inversion, CoreXY and CoreXZ conventions,
//! seeded round trips, singular and near-singular matrices, typed errors.
mod support;

use bench_machine::solver::{CartesianSolver, LinearMatrixSolver, Matrix, SolverLayout};
use bench_machine::{build_solver, KinematicsSolver, SolverError, SolverKind};
use support::{assert_all_close, close, template, Rng};

fn layout(n: usize) -> SolverLayout {
    SolverLayout { inputs: (0..n).collect(), outputs: (0..n).map(|i| format!("o{i}")).collect() }
}

#[test]
fn cartesian_identity_maps_actuators_to_axes() {
    let solver = CartesianSolver::identity(3).unwrap();
    let mut out = [0.0; 3];
    solver.forward(&[1.5, -2.0, 7.25], &mut out).unwrap();
    assert_all_close(&out, &[1.5, -2.0, 7.25], 0.0);
    solver.inverse(&[3.0, 4.0, -5.0], &mut out).unwrap();
    assert_all_close(&out, &[3.0, 4.0, -5.0], 0.0);
    assert!(solver.is_linear());
    assert_eq!(solver.describe().kind, SolverKind::Cartesian);
}

#[test]
fn cartesian_per_axis_scale_and_inversion() {
    let solver = CartesianSolver::new(vec![2.0, -1.0, 0.5], layout(3)).unwrap();
    let mut axes = [0.0; 3];
    solver.forward(&[1.0, 1.0, 1.0], &mut axes).unwrap();
    assert_all_close(&axes, &[2.0, -1.0, 0.5], 0.0);
    let mut actuators = [0.0; 3];
    solver.inverse(&axes, &mut actuators).unwrap();
    assert_all_close(&actuators, &[1.0, 1.0, 1.0], 0.0);
    assert!(CartesianSolver::new(vec![0.0], layout(1)).is_err());
}

#[test]
fn corexy_inverse_convention() {
    let solver = LinearMatrixSolver::corexy().unwrap();
    let mut actuators = [0.0; 3];
    solver.inverse(&[10.0, 3.0, 2.0], &mut actuators).unwrap();
    assert_all_close(&actuators, &[13.0, 7.0, 2.0], 0.0);
    let mut axes = [0.0; 3];
    solver.forward(&actuators, &mut axes).unwrap();
    assert!(axes.iter().zip([10.0, 3.0, 2.0]).all(|(a, e)| close(*a, e, 1e-12)));
}

#[test]
fn corexy_seeded_round_trip_10000_points() {
    let solver = LinearMatrixSolver::corexy().unwrap();
    let mut rng = Rng::new(0x5EED_C0DE);
    let (mut actuators, mut back) = ([0.0; 3], [0.0; 3]);
    for _ in 0..10_000 {
        let axes = [rng.range(-500.0, 500.0), rng.range(-500.0, 500.0), rng.range(-100.0, 100.0)];
        solver.inverse(&axes, &mut actuators).unwrap();
        solver.forward(&actuators, &mut back).unwrap();
        for (a, b) in axes.iter().zip(&back) {
            assert!(close(*a, *b, 1e-12 * a.abs().max(1.0)), "{axes:?} -> {back:?}");
        }
    }
}

#[test]
fn corexz_with_reductions() {
    let solver = LinearMatrixSolver::corexz(1.0, 3.0).unwrap();
    let (x, y, z) = (5.0, -2.0, 1.5);
    let mut actuators = [0.0; 3];
    solver.inverse(&[x, y, z], &mut actuators).unwrap();
    assert_all_close(&actuators, &[x + 3.0 * z, x - 3.0 * z, y], 0.0);
    let mut axes = [0.0; 3];
    solver.forward(&actuators, &mut axes).unwrap();
    assert!(close(axes[0], x, 1e-12) && close(axes[1], y, 1e-12) && close(axes[2], z, 1e-12));
}

#[test]
fn singular_matrix_is_rejected() {
    let result = LinearMatrixSolver::from_rows(&[vec![1.0, 1.0], vec![1.0, 1.0]]);
    assert!(matches!(result, Err(SolverError::Singular { .. })), "{:?}", result.err());
}

#[test]
fn near_singular_matrix_is_flagged() {
    let solver = LinearMatrixSolver::from_rows(&[vec![1.0, 1.0], vec![1.0, 1.0 + 1e-7]]).unwrap();
    let description = solver.describe();
    assert!(description.near_singular);
    assert!(description.condition_number > 1e6);
    let well = LinearMatrixSolver::corexy().unwrap().describe();
    assert!(!well.near_singular);
}

#[test]
fn dimension_mismatch_and_nan_are_typed_errors() {
    let solver = LinearMatrixSolver::corexy().unwrap();
    let mut out = [0.0; 3];
    assert_eq!(
        solver.forward(&[1.0, 2.0], &mut out),
        Err(SolverError::DimensionMismatch { expected: 3, got: 2 })
    );
    let mut short = [0.0; 2];
    assert!(matches!(
        solver.inverse(&[1.0, 2.0, 3.0], &mut short),
        Err(SolverError::DimensionMismatch { .. })
    ));
    assert_eq!(solver.forward(&[1.0, f64::NAN, 0.0], &mut out), Err(SolverError::NonFinite));
    let cartesian = CartesianSolver::identity(2).unwrap();
    let mut two = [0.0; 2];
    assert_eq!(cartesian.forward(&[f64::INFINITY, 0.0], &mut two), Err(SolverError::NonFinite));
    assert!(matches!(Matrix::from_rows(&[vec![1.0, 2.0], vec![3.0]]), Err(SolverError::NotSquare { .. })));
}

fn random_matrix(rng: &mut Rng, n: usize) -> Vec<Vec<f64>> {
    (0..n).map(|_| (0..n).map(|_| rng.range(-2.0, 2.0)).collect()).collect()
}

#[test]
fn property_random_invertible_matrices_round_trip() {
    let mut rng = Rng::new(42);
    let mut tested = 0;
    for n in [3usize, 4] {
        let mut accepted = 0;
        while accepted < 200 {
            let rows = random_matrix(&mut rng, n);
            let Ok(solver) = LinearMatrixSolver::from_rows(&rows) else { continue };
            if solver.describe().condition_number >= 1e6 {
                continue;
            }
            accepted += 1;
            let mut axes = vec![0.0; n];
            let (mut actuators, mut back) = (vec![0.0; n], vec![0.0; n]);
            for _ in 0..20 {
                for value in &mut axes {
                    *value = rng.range(-1000.0, 1000.0);
                }
                solver.inverse(&axes, &mut actuators).unwrap();
                solver.forward(&actuators, &mut back).unwrap();
                let scale = axes.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
                for (a, b) in axes.iter().zip(&back) {
                    assert!(close(*a, *b, 1e-9 * scale), "n={n} {rows:?}: {axes:?} -> {back:?}");
                }
                tested += 1;
            }
        }
    }
    assert_eq!(tested, 8000);
}

#[test]
fn build_solver_from_templates() {
    let mill = build_solver(&template("mill_3axis_300")).unwrap();
    assert_eq!(mill.describe().kind, SolverKind::Cartesian);
    assert_eq!(mill.describe().layout.outputs, ["x", "y", "z"]);
    let printer = build_solver(&template("corexy_printer_250")).unwrap();
    let description = printer.describe();
    assert_eq!(description.kind, SolverKind::LinearMatrix);
    assert_eq!(description.layout.inputs.len(), 3, "the extruder actuator is not a solver input");
    let mut axes = [0.0; 3];
    printer.forward(&[250.0, 0.0, 20.0], &mut axes).unwrap();
    assert!(close(axes[0], 125.0, 1e-12) && close(axes[1], 125.0, 1e-12) && close(axes[2], 20.0, 1e-12));
}
