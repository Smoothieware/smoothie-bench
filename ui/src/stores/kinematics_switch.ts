/** Changing the kinematics type: the solver, the joint sources and the motor roles change together. */

// Ours
import type { ActuatorBinding, KinematicsDefinition, MachineDefinition } from '@shared-types/generated';
import type { DefinitionPatch } from './definition_patch';

/** The axes a motion solver produces. */
const SOLVED = ['x', 'y', 'z'];

/** What drives motor `index` (0 to 2) under a kinematics: one axis directly, or an input of the solver. */
function role_of(kinematics: KinematicsDefinition, index: number): ActuatorBinding['role'] {
    const direct = (axis: string): ActuatorBinding['role'] => ({ motion: { axis } });
    switch (kinematics.type) {
        case 'cartesian':
        case 'five_axis':
            return direct(SOLVED[index] as string);
        case 'linear_matrix':
        case 'custom': {
            const matrix = kinematics.type === 'custom' ? kinematics.matrix : kinematics;
            const row = matrix.matrix_actuator_from_joint[index] ?? [];
            const used = row.flatMap((value, column) => value === 0 ? [] : [{ value, column }]);
            const only = used.length === 1 && used[0]?.value === 1 ? matrix.outputs[used[0].column] : undefined;
            return only === undefined ? { coupled: { solver_input: index } } : direct(only);
        }
        case 'polar':
            return index === 2 ? direct('z') : { coupled: { solver_input: index } };
        case 'delta':
        case 'rotary_delta':
        case 'scara':
            return { coupled: { solver_input: index } };
    }
}

/** Where each motor stands at power-on so that the new solver starts from a reachable pose. */
function power_on_of(definition: MachineDefinition, kinematics: KinematicsDefinition, actuator: number): number {
    const axis = definition.axes.find(item => item.axis_id === SOLVED[actuator]);
    const middle = (item: typeof axis): number => item ? (item.min + item.max) / 2 : 0;
    if (kinematics.type === 'delta') {
        const rise = Math.sqrt(Math.max(kinematics.arm_length ** 2 - kinematics.tower_radius ** 2, 0));
        return middle(definition.axes.find(item => item.axis_id === 'z')) + rise;
    }
    if (kinematics.type === 'rotary_delta' || kinematics.type === 'scara' || kinematics.type === 'polar') return 0;
    return middle(axis);
}

/**
 * The edits that turn the machine into one with `kinematics`, as one undo step. Links, mounts, devices, axes and
 * extruder motors are left alone; only motors 0 to 2 and the joints that follow X, Y and Z are rewired.
 */
export function switch_kinematics(definition: MachineDefinition, kinematics: KinematicsDefinition): DefinitionPatch[] {
    const patches: DefinitionPatch[] = [{ op: 'set', path: '/kinematics', value: kinematics }];
    const is_direct = kinematics.type === 'cartesian' || kinematics.type === 'five_axis';
    definition.tree.joints.forEach((joint, index) => {
        const source = joint.value_source;
        if (!source) return;
        const name = 'axis' in source ? source.axis.axis : 'solver_output' in source ? source.solver_output.joint : null;
        if (name === null || !SOLVED.includes(name)) return;
        const value = is_direct ? { axis: { axis: name } } : { solver_output: { joint: name } };
        patches.push({ op: 'set', path: `/tree/joints/${index}/value_source`, value });
    });
    const rewired = new Set<number>();
    definition.actuators.forEach((binding, index) => {
        const role = binding.role;
        if (binding.actuator > 2 || !('motion' in role || 'coupled' in role)) return;
        const next = role_of(kinematics, binding.actuator);
        if ('motion' in next && !definition.axes.some(item => item.axis_id === next.motion.axis)) return;
        if (JSON.stringify(next) === JSON.stringify(role)) return;
        rewired.add(binding.actuator);
        patches.push({ op: 'set', path: `/actuators/${index}/role`, value: next });
    });
    const is_new_solver = definition.kinematics.type !== kinematics.type;
    definition.power_on.actuator_positions.forEach(([actuator], index) => {
        if (actuator > 2 || !(rewired.has(actuator) || is_new_solver)) return;
        const position = power_on_of(definition, kinematics, actuator);
        patches.push({ op: 'set', path: `/power_on/actuator_positions/${index}`, value: [actuator, position] });
    });
    // A delta's motors are carriage heights: left at zero they would be below the effector.
    if (kinematics.type === 'delta') {
        for (let actuator = 0; actuator <= 2; actuator += 1) {
            if (definition.power_on.actuator_positions.some(([listed]) => listed === actuator)) continue;
            const value = [actuator, power_on_of(definition, kinematics, actuator)];
            patches.push({ op: 'add', path: '/power_on/actuator_positions/-', value });
        }
    }
    return patches;
}
