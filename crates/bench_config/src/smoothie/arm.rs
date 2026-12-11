//! Mapping between a definition's kinematics and the SmoothieV2 arm solution (spec 08 8.7, spec 03 3.3): which
//! `arm_solution` and kinematics-section keys a definition implies. Used by the generator and the checker.
use crate::definition::{KinematicsDefinition, LinearMatrixKinematics};

/// Matrix tolerance of spec 08 8.7.
pub const MATRIX_TOLERANCE: f64 = 1e-9;

/// The firmware arm solution a definition needs, with the kinematics-section keys to write.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpectedArm {
    /// Canonical `arm_solution` value (`cartesian`, `corexy`, `corexz`, `linear_delta`, `rotary_delta`, `morgan`).
    pub arm_solution: &'static str,
    /// Kinematics section and its keys, when the solution has one.
    pub section: Option<(&'static str, Vec<(String, String)>)>,
}

/// Every `arm_solution` spelling of the canonical name (`Robot.cpp`).
#[must_use]
pub fn arm_aliases(canonical: &str) -> &'static [&'static str] {
    match canonical {
        "cartesian" => &["cartesian"],
        "corexy" => &["corexy", "hbot"],
        "corexz" => &["corexz"],
        "linear_delta" => &["linear_delta", "delta", "rostock", "kossel"],
        "rotary_delta" => &["rotary_delta"],
        "morgan" => &["morgan"],
        _ => &[],
    }
}

/// Canonical name of what the firmware builds from `arm_solution` (unknown names fall back to Cartesian).
#[must_use]
pub fn canonical_arm(written: &str) -> &'static str {
    ["corexy", "corexz", "linear_delta", "rotary_delta", "morgan"]
        .into_iter()
        .find(|canonical| arm_aliases(canonical).contains(&written))
        .unwrap_or("cartesian")
}

fn matrix_equal(actual: &[Vec<f64>], expected: &[[f64; 3]; 3]) -> bool {
    actual.len() == 3
        && actual.iter().zip(expected).all(|(row, want)| {
            row.len() == 3 && row.iter().zip(want).all(|(a, b)| (a - b).abs() <= MATRIX_TOLERANCE)
        })
}

/// The CoreXY matrix (`HBotSolution`): alpha = X + Y, beta = X − Y, gamma = Z.
pub const COREXY_MATRIX: [[f64; 3]; 3] = [[1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 0.0, 1.0]];

/// The CoreXZ matrix (`CoreXZSolution`) for reductions `xr`, `zr`.
#[must_use]
pub fn corexz_matrix(xr: f64, zr: f64) -> [[f64; 3]; 3] {
    [[xr, 0.0, zr], [xr, 0.0, -zr], [0.0, 1.0, 0.0]]
}

fn linear_matrix_arm(matrix: &LinearMatrixKinematics) -> Option<ExpectedArm> {
    let rows = &matrix.matrix_actuator_from_joint;
    if rows.len() == 3 && matrix.is_identity() {
        return Some(ExpectedArm { arm_solution: "cartesian", section: None });
    }
    if matrix_equal(rows, &COREXY_MATRIX) {
        return Some(ExpectedArm { arm_solution: "corexy", section: None });
    }
    let (xr, zr) = (rows.first()?.first().copied()?, rows.first()?.get(2).copied()?);
    (xr > 0.0 && zr > 0.0 && matrix_equal(rows, &corexz_matrix(xr, zr))).then(|| ExpectedArm {
        arm_solution: "corexz",
        section: Some(("corexz", vec![("x_reduction".into(), num(xr)), ("z_reduction".into(), num(zr))])),
    })
}

/// Formats a number for `config.ini` (shortest round-trip form, `400` for 400.0).
#[must_use]
pub fn num(value: f64) -> String {
    format!("{value}")
}

/// The arm solution for `kinematics`; `None` when SmoothieV2 has none (`Polar`, `Custom`, other matrices).
#[must_use]
pub fn expected_arm(kinematics: &KinematicsDefinition) -> Option<ExpectedArm> {
    let keys =
        |pairs: Vec<(&str, f64)>| pairs.into_iter().map(|(k, v)| (k.to_owned(), num(v))).collect::<Vec<_>>();
    match kinematics {
        KinematicsDefinition::Cartesian | KinematicsDefinition::FiveAxis(_) => {
            Some(ExpectedArm { arm_solution: "cartesian", section: None })
        }
        KinematicsDefinition::LinearMatrix(matrix) => linear_matrix_arm(matrix),
        KinematicsDefinition::Delta(delta) => {
            let mut pairs = vec![("arm_length", delta.arm_length), ("arm_radius", delta.tower_radius)];
            let names = ["delta_tower1", "delta_tower2", "delta_tower3"];
            let offsets: Vec<String> = names.iter().map(|n| format!("{n}_offset")).collect();
            let angles: Vec<String> = names.iter().map(|n| format!("{n}_angle")).collect();
            for (index, name) in offsets.iter().enumerate() {
                pairs.push((name, delta.tower_radius_trim[index]));
            }
            for (index, name) in angles.iter().enumerate() {
                pairs.push((name, delta.tower_angle_trim_deg[index]));
            }
            Some(ExpectedArm { arm_solution: "linear_delta", section: Some(("linear delta", keys(pairs))) })
        }
        KinematicsDefinition::RotaryDelta(rotary) => {
            let mut pairs = keys(vec![
                ("delta_e", rotary.delta_e),
                ("delta_f", rotary.delta_f),
                ("delta_re", rotary.delta_re),
                ("delta_rf", rotary.delta_rf),
                ("delta_z_offset", rotary.delta_z_offset),
                ("delta_ee_offs", rotary.delta_ee_offs),
                ("delta_tool_offset", rotary.tool_offset),
            ]);
            pairs.push(("delta_mirror_xy".into(), rotary.mirror_xy.to_string()));
            pairs
                .extend(keys(vec![("min_angle", rotary.min_angle_deg), ("max_angle", rotary.max_angle_deg)]));
            Some(ExpectedArm { arm_solution: "rotary_delta", section: Some(("rotary delta", pairs)) })
        }
        KinematicsDefinition::Scara(scara) => Some(ExpectedArm {
            arm_solution: "morgan",
            section: Some((
                "morgan scara",
                keys(vec![
                    ("arm1_length", scara.arm1_length),
                    ("arm2_length", scara.arm2_length),
                    ("morgan_offset_x", scara.offset[0]),
                    ("morgan_offset_y", scara.offset[1]),
                    ("morgan_scaling_x", scara.scaling[0]),
                    ("morgan_scaling_y", scara.scaling[1]),
                    ("morgan_undefined_min", scara.undefined_limits[0]),
                    ("morgan_undefined_max", scara.undefined_limits[1]),
                ]),
            )),
        }),
        KinematicsDefinition::Polar(_) | KinematicsDefinition::Custom(_) => None,
    }
}
