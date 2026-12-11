//! Plan 03 step 3.19: `forward(inverse(p)) == p` for the solver of every bundled template and fixture machine.
//! Polar and custom machines, which no template uses, are derived from two templates.
mod support;

use bench_config::definition::{CustomKinematics, KinematicsDefinition, PolarKinematics};
use bench_config::{machine_template, parse_definition, MachineDefinition, MACHINE_TEMPLATES};
use bench_machine::solver::{build_solver, MorganCore};
use support::Rng;

fn machines() -> Vec<MachineDefinition> {
    let fixtures = [
        include_str!("../../../fixtures/machines/kin_rotary_delta.toml"),
        include_str!("../../../fixtures/machines/kin_morgan.toml"),
        include_str!("../../../fixtures/machines/kin_corexz.toml"),
    ];
    let template = |id: &str| machine_template(id).expect("exists").definition().expect("parses");
    let mut polar = template("mill_3axis_300");
    polar.machine_id = bench_types::MachineId::new("derived_polar");
    polar.kinematics = KinematicsDefinition::Polar(PolarKinematics {
        radius_actuator: polar.actuators[0].actuator,
        angle_actuator: polar.actuators[1].actuator,
        angle_direction_sign: -1,
        angle_zero_offset_deg: 30.0,
    });
    let mut custom = template("corexy_printer_250");
    custom.machine_id = bench_types::MachineId::new("derived_custom");
    let KinematicsDefinition::LinearMatrix(matrix) = custom.kinematics.clone() else { panic!("CoreXY") };
    custom.kinematics = KinematicsDefinition::Custom(CustomKinematics { matrix });
    MACHINE_TEMPLATES
        .iter()
        .map(|t| t.definition().expect("template parses"))
        .chain(fixtures.iter().map(|text| parse_definition(text).expect("fixture parses")))
        .chain([polar, custom])
        .collect()
}

#[test]
fn every_machine_solver_round_trips() {
    for def in machines() {
        let id = def.machine_id.as_str();
        let solver = build_solver(&def).expect("solver");
        let layout = solver.describe().layout;
        let limits: Vec<(f64, f64)> = layout
            .outputs
            .iter()
            .map(|name| {
                def.axes
                    .iter()
                    .find(|a| a.axis_id.0.to_string() == *name)
                    .map_or((-50.0, 50.0), |a| (a.min, a.max))
            })
            .collect();
        // Beyond reach the SCARA firmware clamps the elbow and goes elsewhere: not a round trip by design.
        let morgan = match &def.kinematics {
            KinematicsDefinition::Scara(g) => Some(MorganCore::new(g).expect("geometry")),
            _ => None,
        };
        let mut rng = Rng::new(0xA11_501E);
        let mut actuators = vec![0.0; layout.inputs.len()];
        let mut back = vec![0.0; layout.outputs.len()];
        let (mut reached, mut worst) = (0, 0.0_f64);
        for _ in 0..20_000 {
            let point: Vec<f64> = limits.iter().map(|(low, high)| rng.range(*low, *high)).collect();
            if morgan.as_ref().is_some_and(|m| m.is_clamped(point[0], point[1])) {
                continue;
            }
            if solver.inverse(&point, &mut actuators).is_err()
                || solver.forward(&actuators, &mut back).is_err()
            {
                continue;
            }
            reached += 1;
            for (a, b) in point.iter().zip(&back) {
                worst = worst.max((a - b).abs());
            }
        }
        println!("ROUNDTRIP {id} reached={reached} worst={worst:e}");
        assert!(reached >= 2000, "{id}: only {reached} reachable points");
        assert!(worst <= 1e-6, "{id}: {worst}");
    }
}
