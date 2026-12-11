//! Linear matrix inversion used by `def.matrix_singular`.
use bench_config::definition::LinearMatrixKinematics;
use bench_types::{ActuatorId, JointId};

fn matrix(rows: Vec<Vec<f64>>) -> LinearMatrixKinematics {
    let n = rows.len();
    LinearMatrixKinematics {
        inputs: (0..n).map(|i| ActuatorId(i as u8)).collect(),
        outputs: (0..n).map(|i| JointId::new(format!("j{i}"))).collect(),
        matrix_actuator_from_joint: rows,
    }
}

fn close(a: &[Vec<f64>], b: &[Vec<f64>]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-12))
}

#[test]
fn table_of_inverses() {
    let corexy = matrix(vec![vec![1.0, 1.0, 0.0], vec![1.0, -1.0, 0.0], vec![0.0, 0.0, 1.0]]);
    let expected = vec![vec![0.5, 0.5, 0.0], vec![0.5, -0.5, 0.0], vec![0.0, 0.0, 1.0]];
    assert!(close(&corexy.inverse().expect("corexy invertible"), &expected));
    assert!(!corexy.is_identity());

    let identity = matrix(vec![vec![1.0, 0.0], vec![0.0, 1.0]]);
    assert!(identity.is_identity());
    assert!(close(&identity.inverse().expect("identity invertible"), &identity.matrix_actuator_from_joint));

    // Needs a row swap (zero first pivot).
    let swap = matrix(vec![vec![0.0, 2.0], vec![4.0, 0.0]]);
    assert!(close(&swap.inverse().expect("invertible"), &[vec![0.0, 0.25], vec![0.5, 0.0]]));
}

#[test]
fn singular_non_square_and_non_finite_matrices_have_no_inverse() {
    for rows in [
        vec![vec![1.0, 2.0], vec![2.0, 4.0]],
        vec![vec![0.0, 0.0], vec![0.0, 0.0]],
        vec![vec![1.0, 0.0, 0.0], vec![0.0, 1.0]],
        vec![vec![f64::NAN, 0.0], vec![0.0, 1.0]],
        vec![vec![1.0, 1.0], vec![1.0, 1.0 + 1e-15]],
        vec![],
    ] {
        assert!(matrix(rows.clone()).inverse().is_none(), "{rows:?}");
    }
}
