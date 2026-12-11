//! Plan 03 step 3.4 item 2: 1000 seeded points per solution, firmware `float` code against the bench solvers in
//! `f64`, tolerance 1e-4 mm (the linear delta forward direction is compared through the bench's float mirror
//! `DeltaCore::forward_firmware`, which reproduces the firmware's `float` code and its 4-decimal rounding). Run with `--features firmware` (needs the staged `third_party/SmoothieV2` sources).
#![cfg(feature = "firmware")]
use bench_config::definition::{DeltaKinematics, RotaryDeltaKinematics, ScaraKinematics};
use bench_firmware_parity::{Firmware, Solution};
use bench_machine::solver::{
    CartesianSolver, Composite, DeltaCore, KinematicsSolver, LinearMatrixSolver, Matrix, MorganCore,
    RotaryDeltaCore, SolverLayout,
};

const POINTS: usize = 1000;
const TOLERANCE: f64 = 1e-4;

/// Seeded points in a 300 mm cube centred on zero (xorshift64*, seed fixed).
fn points() -> Vec<[f64; 3]> {
    let mut state: u64 = 0x005e_ed34;
    let mut next = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        #[allow(clippy::cast_precision_loss)]
        let unit = (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64;
        unit * 300.0 - 150.0
    };
    (0..POINTS).map(|_| [next(), next(), next()]).collect()
}

#[allow(clippy::cast_possible_truncation)]
fn f32s(v: [f64; 3]) -> [f32; 3] {
    v.map(|x| x as f32)
}

/// Compares both directions at `points`; the forward direction is fed the bench's actuator values.
fn check(solution: Solution, keys: &[(&str, f64)], solver: &dyn KinematicsSolver, points: Vec<[f64; 3]>) {
    check_with(solution, keys, solver, points, None);
}

/// Like [`check`]; `mirror` replaces the solver's `f64` forward direction with a float mirror of the firmware.
fn check_with(
    solution: Solution,
    keys: &[(&str, f64)],
    solver: &dyn KinematicsSolver,
    points: Vec<[f64; 3]>,
    mirror: Option<&dyn Fn([f32; 3]) -> [f32; 3]>,
) {
    let firmware = Firmware::new(solution, keys);
    let (mut inverse_worst, mut forward_worst, mut count) = (0.0f64, 0.0f64, 0);
    for p in points {
        // Inputs rounded to f32 first, so both sides see the same point.
        let p32 = f32s(p);
        let p64 = p32.map(f64::from);
        let mut bench = [0.0; 3];
        if solver.inverse(&p64, &mut bench).is_err() {
            continue;
        }
        let theirs = firmware.inverse(p32);
        let mut back = [0.0; 3];
        let actuators = f32s(bench).map(f64::from);
        if solver.forward(&actuators, &mut back).is_err() {
            continue;
        }
        if let Some(mirror) = mirror {
            back = mirror(f32s(bench)).map(f64::from);
        }
        let their_back = firmware.forward(f32s(bench));
        for i in 0..3 {
            inverse_worst = inverse_worst.max((bench[i] - f64::from(theirs[i])).abs());
            forward_worst = forward_worst.max((back[i] - f64::from(their_back[i])).abs());
        }
        count += 1;
    }
    println!(
        "PARITY {solution:?} points={count} worst_inverse={inverse_worst:e} worst_forward={forward_worst:e}"
    );
    assert!(count >= POINTS * 9 / 10, "{solution:?}: only {count} comparable points");
    let (inverse_limit, forward_limit) = (TOLERANCE, TOLERANCE);
    assert!(inverse_worst <= inverse_limit, "{solution:?}: inverse differs by {inverse_worst}");
    assert!(forward_worst <= forward_limit, "{solution:?}: forward differs by {forward_worst}");
}

/// The seeded points scaled into the box `centre ± half`.
fn boxed(centre: [f64; 3], half: [f64; 3]) -> Vec<[f64; 3]> {
    points().into_iter().map(|p| std::array::from_fn(|i| centre[i] + p[i] / 150.0 * half[i])).collect()
}

fn alone() -> SolverLayout {
    SolverLayout { inputs: Vec::new(), outputs: Vec::new() }
}

#[test]
fn cartesian_matches_the_firmware() {
    check(Solution::Cartesian, &[], &CartesianSolver::identity(3).unwrap(), points());
}

#[test]
fn corexy_matches_the_firmware_hbot_solution() {
    check(Solution::HBot, &[], &LinearMatrixSolver::corexy().unwrap(), points());
}

#[test]
fn corexz_matches_the_firmware() {
    let (xr, zr) = (1.0, 3.0);
    let rows: Vec<Vec<f64>> = bench_config::smoothie::arm::corexz_matrix(xr, zr).map(Vec::from).to_vec();
    let layout = SolverLayout { inputs: vec![0, 1, 2], outputs: ["x", "y", "z"].map(str::to_owned).to_vec() };
    let solver = LinearMatrixSolver::new(Matrix::from_rows(&rows).unwrap(), layout).unwrap();
    check(Solution::CoreXz, &[("x_reduction", xr), ("z_reduction", zr)], &solver, points());
}

#[test]
fn linear_delta_matches_the_firmware() {
    let def = DeltaKinematics {
        arm_length: 250.0,
        tower_radius: 124.0,
        tower_radius_trim: [0.5, -0.25, 0.125],
        tower_angle_trim_deg: [0.25, -0.5, 0.125],
        carriage_height_offset: [0.0; 3],
        print_radius: 90.0,
        effector_offset: [0.0; 2],
    };
    let keys = [
        ("arm_length", 250.0),
        ("arm_radius", 124.0),
        ("delta_tower1_offset", 0.5),
        ("delta_tower2_offset", -0.25),
        ("delta_tower3_offset", 0.125),
        ("delta_tower1_angle", 0.25),
        ("delta_tower2_angle", -0.5),
        ("delta_tower3_angle", 0.125),
    ];
    let solver = Composite::new(DeltaCore::new(&def).unwrap(), alone()).unwrap();
    let core = DeltaCore::new(&def).unwrap();
    let mirror = |actuators: [f32; 3]| core.forward_firmware(actuators);
    let points = boxed([0.0, 0.0, 100.0], [63.0, 63.0, 100.0]);
    check_with(Solution::LinearDelta, &keys, &solver, points, Some(&mirror));
}

#[test]
fn rotary_delta_matches_the_firmware() {
    let solver =
        Composite::new(RotaryDeltaCore::new(&RotaryDeltaKinematics::default()).unwrap(), alone()).unwrap();
    check(Solution::RotaryDelta, &[], &solver, boxed([0.0, 0.0, 25.0], [30.0, 30.0, 20.0]));
}

#[test]
fn morgan_matches_the_firmware() {
    let def = ScaraKinematics::default();
    let solver = Composite::new(MorganCore::new(&def).unwrap(), alone()).unwrap();
    check(Solution::Morgan, &[], &solver, boxed([100.0, 100.0, 50.0], [150.0, 100.0, 50.0]));
}

/// The bench's float mirror of the firmware's linear delta forward solution, against the real firmware code.
#[test]
fn linear_delta_float_mirror_matches_the_firmware_forward() {
    let def = DeltaKinematics {
        arm_length: 250.0,
        tower_radius: 124.0,
        tower_radius_trim: [0.5, -0.25, 0.125],
        tower_angle_trim_deg: [0.25, -0.5, 0.125],
        carriage_height_offset: [0.0; 3],
        print_radius: 90.0,
        effector_offset: [0.0; 2],
    };
    let keys = [
        ("arm_length", 250.0),
        ("arm_radius", 124.0),
        ("delta_tower1_offset", 0.5),
        ("delta_tower2_offset", -0.25),
        ("delta_tower3_offset", 0.125),
        ("delta_tower1_angle", 0.25),
        ("delta_tower2_angle", -0.5),
        ("delta_tower3_angle", 0.125),
    ];
    let core = DeltaCore::new(&def).unwrap();
    let solver = Composite::new(core.clone(), alone()).unwrap();
    let firmware = Firmware::new(Solution::LinearDelta, &keys);
    let (mut worst, mut count) = (0.0f64, 0);
    for p in boxed([0.0, 0.0, 100.0], [63.0, 63.0, 100.0]) {
        let mut actuators = [0.0; 3];
        if solver.inverse(&p, &mut actuators).is_err() {
            continue;
        }
        let a32 = f32s(actuators);
        let mine = core.forward_firmware(a32);
        let theirs = firmware.forward(a32);
        for i in 0..3 {
            worst = worst.max(f64::from((mine[i] - theirs[i]).abs()));
        }
        count += 1;
    }
    println!("linear delta float mirror: {count} points, worst forward difference {worst:e} mm");
    assert!(count >= POINTS * 9 / 10, "only {count} comparable points");
    assert!(worst <= 1e-5, "the float mirror differs from the firmware by {worst} mm");
}
