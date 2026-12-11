// External
import type {
    ActuatorBinding, AxisDefinition, AxisEnd, EndstopDefinition, ExtruderDefinition, InputDefinition, MachineDefinition,
} from '@shared-types/generated';

// Ours
import type { DefinitionPatch } from '../../../stores/definition_patch';

/** The axis letters a SmoothieV2 machine can have besides its extruders. */
export const AXIS_LETTERS = ['x', 'y', 'z', 'a', 'b', 'c', 'u', 'v', 'w'] as const;

/** The `[actuator]` instance of each motor, in order (the firmware's fixed names). */
export const ACTUATOR_NAMES = ['alpha', 'beta', 'gamma', 'delta', 'epsilon', 'zeta'] as const;

/** Letters no axis uses yet. */
export function free_axis_ids(definition: MachineDefinition): string[] {
    return AXIS_LETTERS.filter(letter => !definition.axes.some(axis => axis.axis_id === letter));
}

/** The lowest motor of a board no binding uses, or null when all are taken. */
export function free_actuator(definition: MachineDefinition, board: string | null): number | null {
    const taken = new Set(definition.actuators.filter(item => item.board === null || item.board === board).map(item => item.actuator));
    const found = ACTUATOR_NAMES.findIndex((_, index) => !taken.has(index));
    return found < 0 ? null : found;
}

/** A new axis; A, B and C turn, the others slide. */
export function default_axis(axis_id: string): AxisDefinition {
    const is_rotary = ['a', 'b', 'c'].includes(axis_id);
    return {
        axis_id, kind: is_rotary ? 'rotary' : 'linear', min: is_rotary ? -180 : 0, max: is_rotary ? 180 : 100,
        home_position: 0, home_direction: 'none', max_speed: 50, max_acceleration: 500, rotary_wraps: false,
    };
}

/** Adds an axis and, when a motor is free, the motor that drives it. */
export function add_axis(definition: MachineDefinition, axis_id: string, board: string | null): DefinitionPatch[] {
    const axis = default_axis(axis_id);
    const patches: DefinitionPatch[] = [{ op: 'add', path: '/axes/-', value: axis }];
    const actuator = free_actuator(definition, board);
    if (actuator === null) return patches;
    const binding: ActuatorBinding = {
        board: definition.actuators[0]?.board ?? null, actuator, role: { motion: { axis: axis_id } },
        steps_per_unit: axis.kind === 'rotary' ? 100 : 80, direction_sign: 1,
        unit: axis.kind === 'rotary' ? 'degree' : 'millimetre', gear_ratio: 1,
    };
    return [...patches, { op: 'add', path: '/actuators/-', value: binding }];
}

/** Removal patches of one list, from the end so that earlier indexes stay right. */
function removals<T>(path: string, items: readonly T[], is_gone: (item: T) => boolean): DefinitionPatch[] {
    return items.flatMap((item, index) => is_gone(item) ? [{ op: 'remove' as const, path: `${path}/${index}` }] : []).reverse();
}

/** Removes an axis with its motor, its endstops and their inputs. */
export function remove_axis(definition: MachineDefinition, axis_id: string): DefinitionPatch[] {
    const gone = definition.endstops.filter(item => item.axis === axis_id);
    return [
        ...removals('/inputs', definition.inputs, input => gone.some(item => item.input === input.input_id)),
        ...removals('/endstops', definition.endstops, item => item.axis === axis_id),
        ...removals('/actuators', definition.actuators, item => 'motion' in item.role && item.role.motion.axis === axis_id),
        ...removals('/axes', definition.axes, item => item.axis_id === axis_id),
    ];
}

/** `id`, or `id_2`, `id_3` ... until nothing uses it. */
function unused_id(id: string, taken: readonly string[]): string {
    let candidate = id;
    for (let number = 2; taken.includes(candidate); number += 1) candidate = `${id}_${number}`;
    return candidate;
}

/** Adds an endstop together with the input it reads. */
export function add_endstop(
    definition: MachineDefinition, parameters: { axis_id: string; end: AxisEnd; pin: string },
): DefinitionPatch[] {
    const { axis_id, end, pin } = parameters;
    const id = unused_id(`${axis_id}_${end}`, [
        ...definition.endstops.map(item => item.endstop_id), ...definition.inputs.map(item => item.input_id),
    ]);
    const axis = definition.axes.find(item => item.axis_id === axis_id);
    const input: InputDefinition = { input_id: id, pin, active_level: true, latency_us: null, kind: { endstop: { endstop_id: id } } };
    const endstop: EndstopDefinition = {
        endstop_id: id, axis: axis_id, end, input: id, config_instance: `${end}${axis_id}`,
        trigger_position: (end === 'min' ? axis?.min : axis?.max) ?? 0, hysteresis: 0.05, position_basis: 'axis', actuator: null,
    };
    return [{ op: 'add', path: '/inputs/-', value: input }, { op: 'add', path: '/endstops/-', value: endstop }];
}

/** Removes an endstop and the input only it reads. */
export function remove_endstop(definition: MachineDefinition, endstop_id: string): DefinitionPatch[] {
    const gone = definition.endstops.find(item => item.endstop_id === endstop_id);
    if (!gone) return [];
    const is_shared = definition.endstops.some(item => item !== gone && item.input === gone.input);
    return [
        ...removals('/inputs', definition.inputs, input => !is_shared && input.input_id === gone.input),
        ...removals('/endstops', definition.endstops, item => item === gone),
    ];
}

/** A new extruder motor on the next free actuator, optionally with the extruder device it feeds. */
export function add_extruder_motor(
    definition: MachineDefinition, parameters: { board: string | null; with_device: boolean },
): DefinitionPatch[] {
    const actuator = free_actuator(definition, parameters.board);
    if (actuator === null) return [];
    const id = unused_id('extruder', [
        ...definition.peripherals.map(item => item.peripheral_id),
        ...definition.actuators.flatMap(item => 'extruder' in item.role ? [item.role.extruder.extruder_id] : []),
    ]);
    const binding: ActuatorBinding = {
        board: definition.actuators[0]?.board ?? null, actuator, role: { extruder: { extruder_id: id } },
        steps_per_unit: 140, direction_sign: 1, unit: 'millimetre', gear_ratio: 1,
    };
    const patches: DefinitionPatch[] = [{ op: 'add', path: '/actuators/-', value: binding }];
    if (!parameters.with_device) return patches;
    const heater = definition.peripherals.find(item => item.type === 'heater');
    const device: ExtruderDefinition & { type: 'extruder' } = {
        type: 'extruder', peripheral_id: id, name: 'Extruder', attached_to: null, actuator, filament_diameter_mm: 1.75,
        nozzle_diameter_mm: 0.4, hotend: heater?.peripheral_id ?? '', min_extrusion_temp_c: 170,
        spool: { length_mm: 330000, material: 'pla', density_g_cm3: 1.24 }, tool_mount: id, retraction_detection_mm: 0.3,
    };
    return [...patches, { op: 'add', path: '/peripherals/-', value: device }];
}

/** Gives other axes the speed, acceleration and steps per unit of one axis, as one batch. */
export function copy_axis_settings(definition: MachineDefinition, from: string, to: readonly string[]): DefinitionPatch[] {
    const source = definition.axes.find(item => item.axis_id === from);
    if (!source) return [];
    const motor = (axis_id: string): number => definition.actuators.findIndex(item => 'motion' in item.role && item.role.motion.axis === axis_id);
    const steps = definition.actuators[motor(from)]?.steps_per_unit;
    return definition.axes.flatMap((axis, index): DefinitionPatch[] => {
        if (axis.axis_id === from || !to.includes(axis.axis_id)) return [];
        const patches: DefinitionPatch[] = [
            { op: 'set', path: `/axes/${index}/max_speed`, value: source.max_speed },
            { op: 'set', path: `/axes/${index}/max_acceleration`, value: source.max_acceleration },
        ];
        const binding = motor(axis.axis_id);
        if (binding >= 0 && steps !== undefined) patches.push({ op: 'set', path: `/actuators/${binding}/steps_per_unit`, value: steps });
        return patches;
    });
}

/** Quick hints about travel; the server's validation is what counts. */
export function axis_hints(axis: AxisDefinition): string[] {
    const hints: string[] = [];
    if (axis.min >= axis.max) hints.push('Minimum travel must be below maximum travel.');
    else if (axis.home_position < axis.min || axis.home_position > axis.max) hints.push('The home position is outside the travel.');
    return hints;
}
