// External
import { IconAdjustments, IconAxisX, IconCircleDashed, IconRotate360, IconRoute, IconSitemap, IconTriangle, IconVectorBezier2 } from '@tabler/icons-vue';
import type { Component } from 'vue';

// Ours
import type { KinematicsDefinition } from '@shared-types/generated';

/** A choice of the type selector. Several choices may share one `KinematicsDefinition` type (matrix presets). */
export interface KinematicsPreset {
    preset_id: string;
    label: string;
    description: string;
    /** The SmoothieV2 `arm_solution` the board runs; null when it has none (finding `CFG_E016`). */
    arm_solution: string | null;
    icon: Component;
    /** Axes the solver needs. */
    required_axes: readonly string[];
    default_kinematics: () => KinematicsDefinition;
}

/** One number (or flag) of a kinematics, with the `config.ini` key that carries it. */
export interface ParameterField {
    /** Member of `/kinematics`, with an index for one element of a vector. */
    member: string;
    index?: number;
    label: string;
    unit?: string;
    is_flag?: boolean;
    /** `config.ini` section and key; absent for values only the bench knows. */
    config?: readonly [section: string, setting: string];
}

/** A linear matrix over x, y, z (`matrix_actuator_from_joint`). */
function matrix(rows: number[][]): KinematicsDefinition {
    return { type: 'linear_matrix', inputs: [0, 1, 2], outputs: ['x', 'y', 'z'], matrix_actuator_from_joint: rows };
}

/** The CoreXZ matrix for the two reductions (spec 03 3.3; the checker compares exactly these rows). */
export function corexz_matrix(x_reduction: number, z_reduction: number): number[][] {
    return [[x_reduction, 0, z_reduction], [x_reduction, 0, -z_reduction], [0, 1, 0]];
}

/** The selector's choices. Defaults are the firmware's own geometry (fixtures `kin_*` and the templates). */
export const KINEMATICS_PRESETS: readonly KinematicsPreset[] = [
    {
        preset_id: 'cartesian', label: 'Cartesian', description: 'One motor per axis.', arm_solution: 'cartesian',
        icon: IconAxisX, required_axes: ['x', 'y', 'z'], default_kinematics: () => ({ type: 'cartesian' }),
    },
    {
        preset_id: 'corexy', label: 'CoreXY or H-bot', description: 'Two motors move X and Y together.',
        arm_solution: 'corexy', icon: IconRoute, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => matrix([[1, 1, 0], [1, -1, 0], [0, 0, 1]]),
    },
    {
        preset_id: 'corexz', label: 'CoreXZ', description: 'Two motors move X and Z together.', arm_solution: 'corexz',
        icon: IconRoute, required_axes: ['x', 'y', 'z'], default_kinematics: () => matrix(corexz_matrix(1, 3)),
    },
    {
        preset_id: 'delta', label: 'Linear delta', description: 'Three carriages on towers.', arm_solution: 'linear_delta',
        icon: IconTriangle, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'delta', arm_length: 250, tower_radius: 124, tower_radius_trim: [0, 0, 0], tower_angle_trim_deg: [0, 0, 0],
            carriage_height_offset: [0, 0, 0], print_radius: 90, effector_offset: [0, 0],
        }),
    },
    {
        preset_id: 'rotary_delta', label: 'Rotary delta', description: 'Three rotating upper arms.',
        arm_solution: 'rotary_delta', icon: IconRotate360, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'rotary_delta', delta_e: 131.636, delta_f: 190.526, delta_re: 270, delta_rf: 90, delta_z_offset: 290.7,
            delta_ee_offs: 15, tool_offset: 30.5, mirror_xy: true, min_angle_deg: -30, max_angle_deg: 75,
        }),
    },
    {
        preset_id: 'scara', label: 'Morgan SCARA', description: 'Two jointed arms in a plane.', arm_solution: 'morgan',
        icon: IconVectorBezier2, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'scara', arm1_length: 150, arm2_length: 150, offset: [100, -60], scaling: [1, 1], undefined_limits: [0.95, 0.95],
        }),
    },
    {
        preset_id: 'polar', label: 'Polar', description: 'A radius and a turning bed.', arm_solution: null,
        icon: IconCircleDashed, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'polar', radius_actuator: 0, angle_actuator: 1, angle_direction_sign: 1, angle_zero_offset_deg: 0,
        }),
    },
    {
        preset_id: 'five_axis', label: 'Five axis', description: 'Three linear and two rotary axes.',
        arm_solution: 'cartesian', icon: IconSitemap, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'five_axis', arrangement: { table_table: { tilt_axis: 'a', rotate_axis: 'c' } }, pivot_offset: [0, 0, 0],
        }),
    },
    {
        preset_id: 'custom', label: 'Custom matrix', description: 'Any linear matrix, bench only.', arm_solution: null,
        icon: IconAdjustments, required_axes: ['x', 'y', 'z'],
        default_kinematics: () => ({
            type: 'custom', matrix: { inputs: [0, 1, 2], outputs: ['x', 'y', 'z'], matrix_actuator_from_joint: [[1, 0, 0], [0, 1, 0], [0, 0, 1]] },
        }),
    },
];

/** `n` fields over the elements of a vector member. */
function vector(member: string, labels: string[], unit: string, config?: (index: number) => readonly [string, string]): ParameterField[] {
    return labels.map((label, index) => ({ member, index, label, unit, ...(config ? { config: config(index) } : {}) }));
}

/** A single number mirrored in a section of `config.ini`. */
function key(section: string, member: string, label: string, unit: string, setting: string = member): ParameterField {
    return { member, label, unit, config: [section, setting] };
}

const TOWERS = ['tower 1 (210°)', 'tower 2 (330°)', 'tower 3 (90°)'];

/** The parameters of every kinematics type; a new type does not compile until it is listed. */
export const PARAMETER_FIELDS: Record<KinematicsDefinition['type'], readonly ParameterField[]> = {
    cartesian: [],
    linear_matrix: [],
    custom: [],
    five_axis: [],
    delta: [
        key('linear delta', 'arm_length', 'Arm length', 'mm'),
        key('linear delta', 'tower_radius', 'Arm radius', 'mm', 'arm_radius'),
        ...vector('tower_radius_trim', TOWERS.map(name => `Radius trim, ${name}`), 'mm', i => ['linear delta', `delta_tower${i + 1}_offset`]),
        ...vector('tower_angle_trim_deg', TOWERS.map(name => `Angle trim, ${name}`), '°', i => ['linear delta', `delta_tower${i + 1}_angle`]),
        { member: 'print_radius', label: 'Print radius (bench only, not in config.ini)', unit: 'mm' },
        ...vector('effector_offset', ['Effector offset X (bench only)', 'Effector offset Y (bench only)'], 'mm'),
        ...vector('carriage_height_offset', TOWERS.map(name => `Endstop mounting offset, ${name} (bench only)`), 'mm'),
    ],
    rotary_delta: [
        ...(['delta_e', 'delta_f', 'delta_re', 'delta_rf', 'delta_z_offset', 'delta_ee_offs'] as const)
            .map(member => key('rotary delta', member, member, 'mm')),
        key('rotary delta', 'tool_offset', 'Tool offset', 'mm', 'delta_tool_offset'),
        { member: 'mirror_xy', label: 'Mirror X and Y', is_flag: true, config: ['rotary delta', 'delta_mirror_xy'] },
        key('rotary delta', 'min_angle_deg', 'Lowest arm angle', '°', 'min_angle'),
        key('rotary delta', 'max_angle_deg', 'Highest arm angle', '°', 'max_angle'),
    ],
    scara: [
        key('morgan scara', 'arm1_length', 'Inner arm length', 'mm'),
        key('morgan scara', 'arm2_length', 'Outer arm length', 'mm'),
        ...vector('offset', ['Tower offset X', 'Tower offset Y'], 'mm', i => ['morgan scara', i === 0 ? 'morgan_offset_x' : 'morgan_offset_y']),
        ...vector('scaling', ['Scaling X', 'Scaling Y'], '', i => ['morgan scara', i === 0 ? 'morgan_scaling_x' : 'morgan_scaling_y']),
        ...vector('undefined_limits', ['Undefined region, minimum', 'Undefined region, maximum'], '', i => ['morgan scara', i === 0 ? 'morgan_undefined_min' : 'morgan_undefined_max']),
    ],
    polar: [
        { member: 'radius_actuator', label: 'Radius motor number' },
        { member: 'angle_actuator', label: 'Angle motor number' },
        { member: 'angle_direction_sign', label: 'Angle direction (1 or -1)' },
        { member: 'angle_zero_offset_deg', label: 'Angle zero offset', unit: '°' },
    ],
};

/** The selector choice a stored kinematics corresponds to. */
export function preset_of(kinematics: KinematicsDefinition): string {
    if (kinematics.type !== 'linear_matrix') return kinematics.type;
    const [first, second, third] = kinematics.matrix_actuator_from_joint;
    const is = (row: number[] | undefined, want: number[]): boolean => row !== undefined && want.every((v, i) => row[i] === v);
    if (is(first, [1, 1, 0]) && is(second, [1, -1, 0]) && is(third, [0, 0, 1])) return 'corexy';
    const [xr, , zr] = first ?? [];
    if (xr && zr && corexz_matrix(xr, zr).every((row, i) => is(kinematics.matrix_actuator_from_joint[i], row))) return 'corexz';
    return 'custom';
}
