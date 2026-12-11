// External
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import {
    add_axis, add_endstop, add_extruder_motor, axis_hints, copy_axis_settings, default_axis, free_actuator,
    free_axis_ids, remove_axis, remove_endstop,
} from '../components/configuration/axes/axis_patches';
import { pin_options } from '../components/configuration/fields/pin_options';
import { is_board_declarations } from '../services/library_guards';
import { axis_rows } from '../components/configuration/axes/axis_rows';
import { apply_patches } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';

/** SYNTHETIC machine: only the members these edits touch. */
function machine(): MachineDefinition {
    const axis = (axis_id: string): object => ({ ...default_axis(axis_id), max: 300 });
    return {
        axes: [axis('x'), axis('y')],
        actuators: ['x', 'y'].map((name, actuator) => ({ board: null, actuator, role: { motion: { axis: name } }, steps_per_unit: 80 + actuator })),
        endstops: [], inputs: [], peripherals: [],
    } as unknown as MachineDefinition;
}

/** The machine after one batch of edits. */
function after(definition: MachineDefinition, patches: DefinitionPatch[]): MachineDefinition {
    const result = apply_patches({ document: definition, patches });
    if (!result.is_ok) throw new Error(result.error);
    return result.document;
}

describe('axis edits', () => {
    it('adds an axis on the next free motor and removes it with all that is its own', () => {
        const added = after(machine(), add_axis(machine(), 'a', null));
        expect(added.axes[2]).toMatchObject({ axis_id: 'a', kind: 'rotary' });
        expect(added.actuators[2]).toMatchObject({ actuator: 2, unit: 'degree', role: { motion: { axis: 'a' } } });
        expect(free_axis_ids(added)).not.toContain('a');
        const with_stop = after(added, add_endstop(added, { axis_id: 'a', end: 'min', pin: 'PD0' }));
        const gone = after(with_stop, remove_axis(with_stop, 'a'));
        expect(gone).toEqual(machine());
    });

    it('adds and removes an endstop with its input, with ids that do not collide', () => {
        const once = after(machine(), add_endstop(machine(), { axis_id: 'x', end: 'max', pin: 'PD0' }));
        const twice = after(once, add_endstop(once, { axis_id: 'x', end: 'max', pin: 'PD1' }));
        expect(twice.endstops.map(item => item.endstop_id)).toEqual(['x_max', 'x_max_2']);
        expect(twice.endstops[0]).toMatchObject({ config_instance: 'maxx', trigger_position: 300 });
        const less = after(twice, remove_endstop(twice, 'x_max'));
        expect(less.inputs.map(item => item.input_id)).toEqual(['x_max_2']);
    });

    it('offers the extruder device with a new extruder motor', () => {
        const alone = after(machine(), add_extruder_motor(machine(), { board: null, with_device: false }));
        expect(alone.peripherals).toHaveLength(0);
        const both = after(machine(), add_extruder_motor(machine(), { board: null, with_device: true }));
        expect(both.peripherals[0]).toMatchObject({ type: 'extruder', actuator: 2 });
    });

    it('has no motor left after six', () => {
        let full = machine();
        for (const id of ['z', 'a', 'b', 'c']) full = after(full, add_axis(full, id, null));
        expect(free_actuator(full, null)).toBeNull();
        expect(add_axis(full, 'u', null)).toHaveLength(1);
    });

    it('copies settings to the chosen axes only', () => {
        const copied = after(machine(), copy_axis_settings(machine(), 'y', ['x', 'y']));
        expect(copied.actuators.map(item => item.steps_per_unit)).toEqual([81, 81]);
        expect(copy_axis_settings(machine(), 'y', [])).toEqual([]);
    });

    it('hints at impossible travel', () => {
        expect(axis_hints({ ...default_axis('x'), min: 5, max: 5 })).toHaveLength(1);
        expect(axis_hints({ ...default_axis('x'), home_position: 101 })[0]).toContain('home position');
        expect(axis_hints(default_axis('x'))).toEqual([]);
    });

    it('shows the worst finding of an axis or its motor', () => {
        const report = { errors: [{ path: '/actuators/1/steps_per_unit' }], warnings: [{ path: '/axes/0' }], compatibility: null };
        const rows = axis_rows(machine(), report as unknown as Parameters<typeof axis_rows>[1]);
        expect(rows.map(row => row.status)).toEqual(['warning', 'error']);
    });
});

describe('running firmware declarations', () => {
    it('marks the pins in use and refuses malformed answers', () => {
        const catalog = { pins: [{ name: 'PD0', function: 'io', capability: 'any', uses: [] }] };
        const options = pin_options(catalog as unknown as Parameters<typeof pin_options>[0], 'any', ['PD0']);
        expect(options[0]?.detail).toContain('used by the running firmware');
        expect(is_board_declarations({ actuators: [{ actuator: 0, steps_per_mm: 80 }], pins: ['PD0'] })).toBe(true);
        expect(is_board_declarations({ actuators: [{ actuator: 0 }], pins: [] })).toBe(false);
    });
});
