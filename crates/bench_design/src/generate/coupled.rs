//! CoreXY: two belt actuators drive X and Y through the pinned `corexy` arm solution.
use bench_config::definition::{
    ActuatorRole, JointValueSource, KinematicsDefinition, LinearMatrixKinematics,
};
use bench_config::MachineDefinition;
use bench_types::JointId;

pub(super) const COREXY: &str = "corexy";

/// Turns a generated Cartesian gantry into a CoreXY one. Actuators 0 and 1 become the belts (`alpha = x + y`,
/// `beta = x - y`) and the tree joints read the solver outputs instead of single axes.
pub(super) fn install(definition: &mut MachineDefinition) {
    let outputs: Vec<JointId> = definition.axes.iter().map(|axis| JointId::new(axis.axis_id.0.to_string())).collect();
    definition.kinematics = KinematicsDefinition::LinearMatrix(LinearMatrixKinematics {
        inputs: definition.actuators.iter().take(3).map(|binding| binding.actuator).collect(),
        outputs,
        matrix_actuator_from_joint: vec![vec![1.0, 1.0, 0.0], vec![1.0, -1.0, 0.0], vec![0.0, 0.0, 1.0]],
    });
    for (index, binding) in definition.actuators.iter_mut().take(2).enumerate() {
        binding.role = ActuatorRole::Coupled { solver_input: u8::from(index == 1) };
    }
    for joint in &mut definition.tree.joints {
        if let JointValueSource::Axis { axis } = joint.value_source {
            joint.value_source = JointValueSource::SolverOutput { joint: JointId::new(axis.0.to_string()) };
        }
    }
}
