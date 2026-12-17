//! Arm solutions: inverse and forward kinematics round trips.

use super::merged;
use crate::motion::config::Settings;
use crate::motion::kinematics::Arm;
use bench_config::smoothie::reader::ConfigDocument;

fn arm(motion: &str) -> Arm {
    let text = merged(super::CARTESIAN, &format!("[motion control]\n{motion}\n"));
    Settings::from_config(&ConfigDocument::parse_str(&text)).expect("settings").arm
}

fn round_trip(arm: &Arm, c: [f32; 3], tol: f32) {
    let a = arm.inverse(c, false).expect("inverse");
    let back = arm.forward(a).expect("forward");
    for (x, y) in c.iter().zip(back) {
        assert!((x - y).abs() <= tol, "{c:?} -> {a:?} -> {back:?}");
    }
}

#[test]
fn cartesian_and_unknown_are_identity() {
    for name in ["cartesian", "something_else"] {
        let arm = arm(&format!("arm_solution = {name}"));
        assert_eq!(arm, Arm::Cartesian);
        assert_eq!(arm.inverse([1.0, -2.0, 3.5], false), Ok([1.0, -2.0, 3.5]));
        round_trip(&arm, [12.5, -7.25, 3.0], 0.0);
    }
}

#[test]
fn corexy_and_hbot() {
    for name in ["corexy", "hbot"] {
        let arm = arm(&format!("arm_solution = {name}"));
        assert_eq!(arm.inverse([10.0, 3.0, 1.0], false), Ok([13.0, 7.0, 1.0]));
        round_trip(&arm, [12.5, -7.25, 3.0], 1e-5);
    }
}

#[test]
fn corexz_round_trip() {
    let arm = arm("arm_solution = corexz\n[corexz]\nx_reduction = 1.0\nz_reduction = 3.0");
    assert_eq!(arm.inverse([10.0, 5.0, 1.0], false), Ok([13.0, 7.0, 5.0]));
    round_trip(&arm, [12.5, -7.25, 3.0], 1e-4);
}

#[test]
fn linear_delta_round_trip_and_illegal() {
    let arm = arm("arm_solution = linear_delta\n[linear delta]\narm_length = 250\narm_radius = 124");
    assert!(arm.is_delta());
    for c in [[0.0, 0.0, 0.0], [30.0, -20.0, 5.0], [-50.0, 40.0, 100.0]] {
        round_trip(&arm, c, 1e-3);
    }
    // Centre: every tower carriage at sqrt(250² - 124²) above the effector.
    let a = arm.inverse([0.0, 0.0, 0.0], false).expect("inverse");
    let h = (250.0_f32 * 250.0 - 124.0 * 124.0).sqrt();
    assert!(a.iter().all(|v| (v - h).abs() < 1e-2), "{a:?}");
    assert_eq!(
        arm.inverse([400.0, 0.0, 0.0], false),
        Err(crate::motion::kinematics::IkFailure::Halt("ERROR: LinearDelta illegal move. HALTED"))
    );
}

#[test]
fn rotary_delta_round_trip() {
    let arm = arm("arm_solution = rotary_delta");
    assert!(arm.is_delta());
    for angles in [[0.0, 0.0, 0.0], [10.0, 20.0, 15.0], [-5.0, 30.0, 2.0]] {
        let c = arm.forward(angles).expect("forward");
        let back = arm.inverse(c, true).expect("inverse");
        for (x, y) in angles.iter().zip(back) {
            assert!((x - y).abs() < 1e-2, "{angles:?} -> {c:?} -> {back:?}");
        }
    }
}

#[test]
fn morgan_round_trip() {
    let arm = arm("arm_solution = morgan");
    for c in [[100.0, 50.0, 0.0], [-80.0, 120.0, 5.0], [60.0, 150.0, -2.0]] {
        round_trip(&arm, c, 1e-3);
    }
}
