//! Stage A checks: `def.matrix_singular`, `def.kinematics_geometry`, `def.no_firmware_solution`,
//! `def.five_axis_unbalanced` and references from the solver to actuators and axes.
use super::names::Names;
use crate::definition::{
    AxisKind, JointKind, JointValueSource, KinematicsDefinition, LinearMatrixKinematics, MachineDefinition,
};
use crate::finding::{
    DefinitionFinding, DEF_FIVE_AXIS_UNBALANCED, DEF_KINEMATICS_GEOMETRY, DEF_MATRIX_SINGULAR,
    DEF_NO_FIRMWARE_SOLUTION, DEF_UNKNOWN_REFERENCE,
};
use bench_types::JointId;

/// Solver outputs a `solver_output` joint source may name, when the definition lists them (linear matrix and
/// custom); `None` when the firmware solution defines them.
pub(super) fn solver_outputs(definition: &MachineDefinition) -> Option<&[JointId]> {
    match &definition.kinematics {
        KinematicsDefinition::LinearMatrix(matrix)
        | KinematicsDefinition::Custom(crate::definition::CustomKinematics { matrix }) => {
            Some(&matrix.outputs)
        }
        _ => None,
    }
}

pub(super) fn check(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    match &definition.kinematics {
        KinematicsDefinition::LinearMatrix(matrix) => check_matrix(matrix, "/kinematics", names, out),
        KinematicsDefinition::Custom(custom) => {
            check_matrix(&custom.matrix, "/kinematics/matrix", names, out);
            out.push(no_firmware_solution("custom"));
        }
        KinematicsDefinition::Polar(polar) => {
            for (field, actuator) in
                [("radius_actuator", polar.radius_actuator), ("angle_actuator", polar.angle_actuator)]
            {
                if !names.actuators.contains(&actuator) {
                    out.push(DefinitionFinding::new(
                        DEF_UNKNOWN_REFERENCE,
                        format!("/kinematics/{field}"),
                        format!("actuator `{}` does not exist", actuator.0),
                    ));
                }
            }
            out.push(no_firmware_solution("polar"));
        }
        KinematicsDefinition::Delta(delta) => {
            if !(delta.arm_length.is_finite()
                && delta.tower_radius > 0.0
                && delta.arm_length > delta.tower_radius)
            {
                out.push(geometry(
                    "/kinematics/arm_length",
                    format!(
                        "delta arm length {} mm must exceed the tower radius {} mm (both positive)",
                        delta.arm_length, delta.tower_radius
                    ),
                ));
            }
            if !(delta.print_radius > 0.0 && delta.print_radius < delta.tower_radius + delta.arm_length) {
                out.push(geometry(
                    "/kinematics/print_radius",
                    format!("delta print radius {} mm is not reachable", delta.print_radius),
                ));
            }
        }
        KinematicsDefinition::RotaryDelta(rotary) => {
            let lengths = [rotary.delta_e, rotary.delta_f, rotary.delta_re, rotary.delta_rf];
            if !lengths.iter().all(|l| l.is_finite() && *l > 0.0) || rotary.delta_re <= rotary.delta_rf {
                out.push(geometry(
                    "/kinematics/delta_re",
                    format!(
                        "rotary delta lengths must be positive and the forearm ({} mm) longer than the upper arm ({} mm)",
                        rotary.delta_re, rotary.delta_rf
                    ),
                ));
            }
        }
        KinematicsDefinition::FiveAxis(five) => {
            check_five_axis(definition, five.arrangement.axes(), names, out);
        }
        KinematicsDefinition::Cartesian | KinematicsDefinition::Scara(_) => {}
    }
}

fn check_matrix(
    matrix: &LinearMatrixKinematics,
    base: &str,
    names: &Names<'_>,
    out: &mut Vec<DefinitionFinding>,
) {
    for (index, actuator) in matrix.inputs.iter().enumerate() {
        if !names.actuators.contains(actuator) {
            out.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                format!("{base}/inputs/{index}"),
                format!("actuator `{}` does not exist", actuator.0),
            ));
        }
    }
    let rows = matrix.matrix_actuator_from_joint.len();
    let shape_ok = rows == matrix.inputs.len() && rows == matrix.outputs.len();
    if !shape_ok || matrix.inverse().is_none() {
        let reason = if shape_ok {
            "has no inverse".to_owned()
        } else {
            format!(
                "must be square with one row per input ({}) and one column per output ({})",
                matrix.inputs.len(),
                matrix.outputs.len()
            )
        };
        out.push(DefinitionFinding::new(
            DEF_MATRIX_SINGULAR,
            format!("{base}/matrix_actuator_from_joint"),
            format!("the actuator-from-joint matrix {reason}"),
        ));
    }
}

fn check_five_axis(
    definition: &MachineDefinition,
    arrangement_axes: [bench_types::AxisId; 2],
    names: &Names<'_>,
    out: &mut Vec<DefinitionFinding>,
) {
    for axis in arrangement_axes {
        if !names.axes.contains(&axis) {
            out.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                "/kinematics/arrangement",
                format!("axis `{}` does not exist", axis.0),
            ));
            continue;
        }
        let rotary = definition.axes.iter().any(|a| a.axis_id == axis && a.kind == AxisKind::Rotary);
        let driven = definition.tree.joints.iter().any(|joint| {
            joint.kind == JointKind::Revolute
                && matches!(joint.value_source, JointValueSource::Axis { axis: a } if a == axis)
        });
        if !(rotary && driven) {
            out.push(
                DefinitionFinding::new(
                    DEF_FIVE_AXIS_UNBALANCED,
                    "/kinematics/arrangement",
                    format!(
                        "arrangement axis {} is {} and {} by a revolute joint of the tree",
                        axis.0,
                        if rotary { "rotary" } else { "not rotary" },
                        if driven { "is driven" } else { "is not driven" }
                    ),
                )
                .with_suggestion("make the axis rotary and drive a revolute joint with it"),
            );
        }
    }
}

fn geometry(path: &str, message: String) -> DefinitionFinding {
    DefinitionFinding::new(DEF_KINEMATICS_GEOMETRY, path, message)
}

fn no_firmware_solution(kind: &str) -> DefinitionFinding {
    DefinitionFinding::new(
        DEF_NO_FIRMWARE_SOLUTION,
        "/kinematics",
        format!(
            "{kind} kinematics has no SmoothieV2 arm solution: the board must run `cartesian` (CFG_E016)"
        ),
    )
}
