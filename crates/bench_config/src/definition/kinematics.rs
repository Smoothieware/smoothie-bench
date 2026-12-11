//! Stage A kinematics definitions (spec 03 3.3). Parameter sets follow the SmoothieV2 arm solutions.
use bench_types::{ActuatorId, AxisId, JointId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Which solver turns actuator positions into joint values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KinematicsDefinition {
    /// Identity through `ActuatorRole::Motion` (`arm_solution = cartesian`).
    Cartesian,
    /// CoreXY, CoreXZ, H-bot or another linear coupling.
    LinearMatrix(LinearMatrixKinematics),
    /// Linear delta (`arm_solution = linear_delta`).
    Delta(DeltaKinematics),
    /// Rotary delta (`arm_solution = rotary_delta`).
    RotaryDelta(RotaryDeltaKinematics),
    /// Morgan SCARA (`arm_solution = morgan`).
    Scara(ScaraKinematics),
    /// Radius, angle, Z; bench only (the board runs `cartesian`).
    Polar(PolarKinematics),
    /// Cartesian solver with rotations in the tree (`arm_solution = cartesian`).
    FiveAxis(FiveAxisKinematics),
    /// Linear matrix plus tree; bench only.
    Custom(CustomKinematics),
}

/// `actuators = M × joints` (spec 03 3.3.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct LinearMatrixKinematics {
    /// Actuators that feed the matrix (rows).
    pub inputs: Vec<ActuatorId>,
    /// Solver outputs they drive (columns); tree joints read them through `JointValueSource::SolverOutput`.
    pub outputs: Vec<JointId>,
    /// Dimensionless coupling matrix M, rows = inputs, columns = outputs.
    pub matrix_actuator_from_joint: Vec<Vec<f64>>,
}

impl LinearMatrixKinematics {
    /// `M⁻¹` (joints from actuators), or `None` when M is not square, has a non-finite entry or is singular.
    #[must_use]
    pub fn inverse(&self) -> Option<Vec<Vec<f64>>> {
        let size = self.inputs.len();
        let square = size > 0
            && self.outputs.len() == size
            && self.matrix_actuator_from_joint.len() == size
            && self
                .matrix_actuator_from_joint
                .iter()
                .all(|row| row.len() == size && row.iter().all(|v| v.is_finite()));
        if !square {
            return None;
        }
        invert(&self.matrix_actuator_from_joint)
    }

    /// Whether M is the identity (within 1e-12).
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.matrix_actuator_from_joint.iter().enumerate().all(|(row, values)| {
            values
                .iter()
                .enumerate()
                .all(|(column, value)| (value - f64::from(u8::from(row == column))).abs() < 1e-12)
        })
    }
}

/// Gauss-Jordan elimination with partial pivoting; a pivot below 1e-12 times the largest entry is singular.
fn invert(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let size = matrix.len();
    let scale = matrix.iter().flatten().fold(0.0_f64, |m, v| m.max(v.abs()));
    if scale <= 0.0 {
        return None;
    }
    let mut work: Vec<Vec<f64>> = matrix
        .iter()
        .enumerate()
        .map(|(row, values)| {
            let mut extended = values.clone();
            extended.extend((0..size).map(|column| f64::from(u8::from(row == column))));
            extended
        })
        .collect();
    for column in 0..size {
        let pivot_row =
            (column..size).max_by(|a, b| work[*a][column].abs().total_cmp(&work[*b][column].abs()))?;
        if work[pivot_row][column].abs() < 1e-12 * scale {
            return None;
        }
        work.swap(column, pivot_row);
        let pivot = work[column][column];
        for value in &mut work[column] {
            *value /= pivot;
        }
        let pivot_values = work[column].clone();
        for (row, values) in work.iter_mut().enumerate() {
            if row == column {
                continue;
            }
            let factor = values[column];
            for (value, pivot_value) in values.iter_mut().zip(&pivot_values) {
                *value -= factor * pivot_value;
            }
        }
    }
    Some(work.into_iter().map(|row| row[size..].to_vec()).collect())
}

/// Linear delta, mapped to `[linear delta]` (spec 03 3.3.3). The firmware has no per-arm trim and no Z offset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct DeltaKinematics {
    /// Diagonal rod length L, mm (`arm_length`, firmware default 250).
    pub arm_length: f64,
    /// Horizontal hinge-to-hinge distance with the effector centred, mm (`arm_radius`, firmware default 124).
    pub tower_radius: f64,
    /// Per-tower radius trims, mm (`delta_tower1_offset` .. `delta_tower3_offset`, default 0).
    #[serde(default)]
    pub tower_radius_trim: [f64; 3],
    /// Per-tower angle trims, degrees, added to the fixed 210, 330, 90 (`delta_tower1_angle` .., default 0).
    #[serde(default)]
    pub tower_angle_trim_deg: [f64; 3],
    /// Physical endstop mounting error per tower, mm (bench only, default 0).
    #[serde(default)]
    pub carriage_height_offset: [f64; 3],
    /// Travel limit cylinder radius, mm (bench only).
    pub print_radius: f64,
    /// Tool offset in the effector plane, mm (bench only, default 0).
    #[serde(default)]
    pub effector_offset: [f64; 2],
}

/// Rotary delta, Trossen formulation of `RotaryDeltaSolution.cpp` (spec 03 3.3.4). Missing keys take the
/// firmware defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct RotaryDeltaKinematics {
    /// Effector equilateral triangle side, mm (default 131.636).
    pub delta_e: f64,
    /// Base equilateral triangle side, mm (default 190.526).
    pub delta_f: f64,
    /// Forearm (rod) length, mm (default 270.0).
    pub delta_re: f64,
    /// Upper arm (servo horn) length, mm (default 90.0).
    pub delta_rf: f64,
    /// Base pulley plane to bed, mm (default 290.7).
    pub delta_z_offset: f64,
    /// Ball-joint plane to effector bottom, mm (default 15.0).
    pub delta_ee_offs: f64,
    /// Ball-joint plane to tool tip, mm (key `delta_tool_offset`, default 30.5).
    pub tool_offset: f64,
    /// Negate X and Y (key `delta_mirror_xy`, default true).
    pub mirror_xy: bool,
    /// Lower arm angle limit, degrees (key `min_angle`, default −45).
    pub min_angle_deg: f64,
    /// Upper arm angle limit, degrees (key `max_angle`, default 70).
    pub max_angle_deg: f64,
}

impl Default for RotaryDeltaKinematics {
    fn default() -> Self {
        Self {
            delta_e: 131.636,
            delta_f: 190.526,
            delta_re: 270.0,
            delta_rf: 90.0,
            delta_z_offset: 290.7,
            delta_ee_offs: 15.0,
            tool_offset: 30.5,
            mirror_xy: true,
            min_angle_deg: -45.0,
            max_angle_deg: 70.0,
        }
    }
}

/// Morgan SCARA, `[morgan scara]` (spec 03 3.3.5). Missing keys take the firmware defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct ScaraKinematics {
    /// Arm 1 length, mm (`arm1_length`, default 150).
    pub arm1_length: f64,
    /// Arm 2 length, mm (`arm2_length`, default 150).
    pub arm2_length: f64,
    /// `morgan_offset_x`, `morgan_offset_y`, mm (default 100, −60).
    pub offset: [f64; 2],
    /// `morgan_scaling_x`, `morgan_scaling_y`, dimensionless (default 1).
    pub scaling: [f64; 2],
    /// `morgan_undefined_min`, `morgan_undefined_max`: clamp of cos ψ, dimensionless (default 0.95).
    pub undefined_limits: [f64; 2],
}

impl Default for ScaraKinematics {
    fn default() -> Self {
        Self {
            arm1_length: 150.0,
            arm2_length: 150.0,
            offset: [100.0, -60.0],
            scaling: [1.0, 1.0],
            undefined_limits: [0.95, 0.95],
        }
    }
}

/// Polar machine (spec 03 3.3.6): `X = r cos θ`, `Y = r sin θ`, Z direct.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PolarKinematics {
    /// Linear actuator giving the radius r (mm).
    pub radius_actuator: ActuatorId,
    /// Rotary actuator giving the angle θ (degrees).
    pub angle_actuator: ActuatorId,
    /// +1 or −1 applied to θ (default +1).
    #[serde(default = "default_sign")]
    pub angle_direction_sign: i8,
    /// θ at actuator position zero, degrees (default 0).
    #[serde(default)]
    pub angle_zero_offset_deg: f64,
}

fn default_sign() -> i8 {
    1
}

/// Five-axis arrangement (spec 03 3.3.7); the tree carries the rotations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FiveAxisKinematics {
    /// Which rotary axes sit where.
    pub arrangement: FiveAxisArrangement,
    /// Rotation centre to reference point, mm (display and warnings; default 0).
    #[serde(default)]
    pub pivot_offset: [f64; 3],
}

/// Where the two rotary axes of a five-axis machine are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum FiveAxisArrangement {
    /// Trunnion: `tilt_axis` tilts the table, `rotate_axis` rotates on it.
    TableTable {
        /// Tilting axis (A).
        tilt_axis: AxisId,
        /// Rotating axis (C).
        rotate_axis: AxisId,
    },
    /// Both rotations on the spindle head.
    HeadHead {
        /// First rotation in the head chain.
        first_axis: AxisId,
        /// Second rotation in the head chain.
        second_axis: AxisId,
    },
    /// One rotation on the head, one on the table.
    HeadTable {
        /// Head rotation (B).
        head_axis: AxisId,
        /// Table rotation (C).
        table_axis: AxisId,
    },
}

impl FiveAxisArrangement {
    /// The two rotary axes the arrangement names.
    #[must_use]
    pub fn axes(&self) -> [AxisId; 2] {
        match self {
            Self::TableTable { tilt_axis, rotate_axis } => [*tilt_axis, *rotate_axis],
            Self::HeadHead { first_axis, second_axis } => [*first_axis, *second_axis],
            Self::HeadTable { head_axis, table_axis } => [*head_axis, *table_axis],
        }
    }
}

/// Bench-only linear coupling (spec 03 3.3.8); expression variants are not part of schema version 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct CustomKinematics {
    /// The coupling matrix.
    pub matrix: LinearMatrixKinematics,
}
