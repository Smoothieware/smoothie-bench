//! Non-linear solvers (plan 03 steps 3.15 to 3.17): seeded round trips, symmetry, unreachable points.
mod support;

use bench_config::definition::{DeltaKinematics, RotaryDeltaKinematics, ScaraKinematics};
use bench_machine::solver::{
    Composite, ContinuousAngle, Core3, DeltaCore, MorganCore, PolarCore, RotaryDeltaCore, SolverLayout,
};
use bench_machine::{KinematicsSolver, SolverError};
use support::{assert_all_close, close, Rng};

fn delta_def() -> DeltaKinematics {
    DeltaKinematics {
        arm_length: 250.0,
        tower_radius: 124.0,
        tower_radius_trim: [0.0; 3],
        tower_angle_trim_deg: [0.0; 3],
        carriage_height_offset: [0.0; 3],
        print_radius: 90.0,
        effector_offset: [0.0; 2],
    }
}

fn round_trip(core: &impl Core3, points: impl Iterator<Item = [f64; 3]>, tolerance: f64) {
    let mut count = 0;
    for point in points {
        let actuators = core.inverse(point).unwrap_or_else(|e| panic!("{point:?}: {e}"));
        let back = core.forward(actuators).unwrap_or_else(|e| panic!("{point:?}: {e}"));
        for (a, b) in point.iter().zip(&back) {
            assert!(close(*a, *b, tolerance), "{point:?} -> {actuators:?} -> {back:?}");
        }
        count += 1;
    }
    assert!(count >= 1000, "{count} points");
}

fn cylinder(seed: u64, radius: f64, low: f64, high: f64) -> impl Iterator<Item = [f64; 3]> {
    let mut rng = Rng::new(seed);
    (0..10_000).map(move |_| {
        let (sin, cos) = rng.range(0.0, std::f64::consts::TAU).sin_cos();
        let r = radius * rng.range(0.0, 1.0).sqrt();
        [r * cos, r * sin, rng.range(low, high)]
    })
}

#[test]
fn linear_delta_round_trip_with_trims_and_bench_offsets() {
    let plain = DeltaCore::new(&delta_def()).unwrap();
    round_trip(&plain, cylinder(1, 90.0, 0.0, 200.0), 1e-9);
    let trimmed = DeltaKinematics {
        tower_radius_trim: [0.4, -0.3, 0.1],
        tower_angle_trim_deg: [0.2, -0.1, 0.3],
        carriage_height_offset: [0.5, -0.2, 0.1],
        effector_offset: [1.0, -2.0],
        ..delta_def()
    };
    round_trip(&DeltaCore::new(&trimmed).unwrap(), cylinder(2, 90.0, -10.0, 200.0), 1e-9);
}

#[test]
fn linear_delta_symmetry_and_origin() {
    let core = DeltaCore::new(&delta_def()).unwrap();
    let centre = core.inverse([0.0; 3]).unwrap();
    let expected = (250.0_f64 * 250.0 - 124.0 * 124.0).sqrt();
    assert_all_close(&centre, &[expected; 3], 1e-9);
    assert_all_close(&core.firmware_origin(), &centre, 0.0);
    // Rotating the effector by 120 degrees moves each tower's height to the next tower.
    let a = core.inverse([40.0, 10.0, 5.0]).unwrap();
    let (sin, cos) = 120.0_f64.to_radians().sin_cos();
    let b = core.inverse([40.0 * cos - 10.0 * sin, 40.0 * sin + 10.0 * cos, 5.0]).unwrap();
    assert_all_close(&b, &[a[2], a[0], a[1]], 1e-9);
}

#[test]
fn linear_delta_unreachable_and_no_solution() {
    let core = DeltaCore::new(&delta_def()).unwrap();
    assert!(matches!(core.inverse([400.0, 0.0, 0.0]), Err(SolverError::Unreachable(_))));
    assert!(matches!(core.forward([0.0, 2000.0, -2000.0]), Err(SolverError::Unreachable(_))));
    assert!(DeltaCore::new(&DeltaKinematics { arm_length: 100.0, ..delta_def() }).is_err());
}

#[test]
fn rotary_delta_round_trip_and_limits() {
    let core = RotaryDeltaCore::new(&RotaryDeltaKinematics::default()).unwrap();
    // Only poses with every arm inside min_angle..max_angle (-45..70 degrees).
    let probe = core.clone();
    let within = cylinder(3, 60.0, 0.0, 60.0).filter(move |p| {
        probe.inverse(*p).is_ok_and(|angles| angles.iter().all(|a| (-45.0..=70.0).contains(a)))
    });
    round_trip(&core, within, 1e-6);
    let level = core.inverse([0.0, 0.0, 20.0]).unwrap();
    assert_all_close(&level, &[level[0]; 3], 1e-9);
    assert!(matches!(core.inverse([1000.0, 0.0, 0.0]), Err(SolverError::Unreachable(_))));
    assert!(matches!(core.forward([200.0, 0.0, 0.0]), Err(SolverError::Unreachable(_))));
}

#[test]
fn morgan_round_trip_in_the_unclamped_region_for_equal_arms() {
    let def = ScaraKinematics { scaling: [1.02, 0.98], ..ScaraKinematics::default() };
    let core = MorganCore::new(&def).unwrap();
    let mut rng = Rng::new(4);
    let inside = MorganCore::new(&def).unwrap();
    let points = std::iter::repeat_with(move || {
        [rng.range(-150.0, 350.0), rng.range(-50.0, 250.0), rng.range(0.0, 100.0)]
    })
    .filter(move |p| !inside.is_clamped(p[0], p[1]))
    .take(10_000);
    round_trip(&core, points, 1e-6);
    // Beyond reach the firmware clamps the elbow: the pose is another point.
    assert!(core.is_clamped(1000.0, 0.0));
    let moved = core.forward(core.inverse([1000.0, 0.0, 0.0]).unwrap()).unwrap();
    assert!((moved[0] - 1000.0).abs() > 100.0);
}

#[test]
fn polar_round_trip_sign_offset_and_unwrapping() {
    let core = PolarCore::new(-1, 30.0);
    round_trip(&core, cylinder(5, 200.0, 0.0, 100.0), 1e-9);
    assert_all_close(&core.forward([10.0, 30.0, 0.0]).unwrap(), &[10.0, 0.0, 0.0], 1e-12);
    let mut angle = ContinuousAngle::new(170.0);
    assert!(close(angle.next(-170.0), 190.0, 1e-12));
    assert!(close(angle.next(10.0), 370.0, 1e-12));
}

#[test]
fn composite_passes_extra_actuators_through() {
    let layout =
        SolverLayout { inputs: vec![0, 1, 2, 3], outputs: ["x", "y", "z", "a"].map(str::to_owned).to_vec() };
    let solver = Composite::new(DeltaCore::new(&delta_def()).unwrap(), layout).unwrap();
    let (mut actuators, mut axes) = ([0.0; 4], [0.0; 4]);
    solver.inverse(&[10.0, 20.0, 30.0, 45.0], &mut actuators).unwrap();
    solver.forward(&actuators, &mut axes).unwrap();
    assert_all_close(&axes, &[10.0, 20.0, 30.0, 45.0], 1e-9);
    assert!(!solver.is_linear());
    let mut origin = [9.0; 4];
    solver.firmware_origin(&mut origin);
    assert!(origin[3] == 0.0 && origin[0] > 200.0);
    assert!(solver.local_scale(&actuators) > 0.1);
}
