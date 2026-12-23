// External
import { describe, expect, it } from 'vitest';

// Ours
import type { HeaterDefaults, MachineDefinition } from '@shared-types/generated';
import { choice_of, DEVICE_FIELDS, DEVICE_VARIANTS } from '../components/configuration/devices/device_fields';
import {
    add_device, devices_of, duplicate_device, mount_offset_path, remove_device, set_extruder_tool,
} from '../components/configuration/devices/device_patches';
import type { DeviceKind } from '../components/configuration/devices/device_patches';
import { laid_out, resized_selection, with_new_slot } from '../components/configuration/devices/slot_patches';
import { apply_patches } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';

/** SYNTHETIC machine: only the members these edits touch. */
function machine(): MachineDefinition {
    return {
        peripherals: [], probes: [], inputs: [], actuators: [], cameras: [], workholding: [],
        tools: [{ mount_id: 'spindle', attached_to: 'head', accepts: ['endmill', 'laser', 'gripper'] }],
        tree: { links: [{ link_id: 'head', attachments: [{ tool_mount: { mount_id: 'spindle', offset: { translation: [0, 0, 0] } } }] }] },
    } as unknown as MachineDefinition;
}

const DEFAULTS = [{ kind: 'hotend', thermal: { active_level: true } }] as unknown as HeaterDefaults[];

/** The machine after one batch of edits. */
function after(definition: MachineDefinition, patches: DefinitionPatch[]): MachineDefinition {
    const result = apply_patches({ document: definition, patches });
    if (!result.is_ok) throw new Error(result.error);
    return result.document;
}

/** A machine with one more device of a kind. */
function added(definition: MachineDefinition, kind: DeviceKind): MachineDefinition {
    return after(definition, add_device(definition, { kind, defaults: DEFAULTS, board: null }));
}

describe('device edits', () => {
    it.each(Object.keys(DEVICE_FIELDS) as DeviceKind[])('adds, duplicates and deletes a %s without leftovers', kind => {
        const one = added(machine(), kind);
        const [first] = devices_of(one, kind);
        const two = after(one, duplicate_device(one, { kind, id: first!.id, board: null }));
        expect(devices_of(two, kind)).toHaveLength(2);
        expect(new Set(devices_of(two, kind).map(item => item.id)).size).toBe(2);
        let gone = two;
        for (const entry of devices_of(two, kind)) gone = after(gone, remove_device(gone, { kind, id: entry.id }));
        expect(gone).toEqual(machine());
    });

    it('puts a new spindle on a mount that takes end mills', () => {
        expect(added(machine(), 'spindle').peripherals[0]).toMatchObject({ tool_mount: 'spindle' });
        expect(mount_offset_path(machine(), 'spindle')).toBe('/tree/links/0/attachments/0/tool_mount/offset/translation');
        expect(mount_offset_path(machine(), 'other')).toBeNull();
    });

    it('makes a mount for a tool that no mount takes', () => {
        const base = { ...machine(), tools: [{ mount_id: 'spindle', attached_to: 'head', accepts: ['endmill' as const] }] } as unknown as MachineDefinition;
        const next = added(base, 'laser');
        expect(next.tools[1]).toMatchObject({ mount_id: 'head_1', attached_to: 'head', accepts: ['laser'] });
        expect(next.peripherals[0]).toMatchObject({ tool_mount: 'head_1', attached_to: 'head' });
        expect(mount_offset_path(next, 'head_1')).toBe('/tree/links/0/attachments/1/tool_mount/offset/translation');
    });

    it('adds no extruder once every motor is taken', () => {
        let full = machine();
        let patches = add_device(full, { kind: 'extruder', defaults: DEFAULTS, board: null });
        for (let count = 0; patches.length > 0 && count < 32; count += 1) {
            full = after(full, patches);
            patches = add_device(full, { kind: 'extruder', defaults: DEFAULTS, board: null });
        }
        expect(patches).toEqual([]);
        expect(devices_of(full, 'extruder').length).toBeGreaterThan(0);
    });

    it('adds no heater until the server defaults are there', () => {
        expect(add_device(machine(), { kind: 'heater', defaults: [], board: null })).toEqual([]);
    });

    it('moves the motor and heater with the tool number', () => {
        const base = added(added(machine(), 'heater'), 'extruder');
        const moved = after(base, set_extruder_tool(base, { id: 'extruder', tool: 1 }));
        expect(moved.actuators[0]?.actuator).toBe(4);
        expect(moved.peripherals.find(item => item.type === 'extruder')).toMatchObject({ actuator: 4 });
        expect(moved.peripherals.find(item => item.type === 'heater')).toMatchObject({ tool_id: 1 });
        expect(set_extruder_tool(base, { id: 'extruder', tool: 3 })).toEqual([]);
    });

    it('describes each variant choice with a default that reads back as that choice', () => {
        for (const variant of Object.values(DEVICE_VARIANTS).flat()) {
            for (const [key, choice] of Object.entries(variant!.choices)) expect(choice_of(choice.create())).toBe(key);
        }
    });

    it('names each field path once per kind', () => {
        for (const fields of Object.values(DEVICE_FIELDS)) expect(new Set(fields.map(item => item.path)).size).toBe(fields.length);
    });
});

describe('tool changer slots', () => {
    it('preserves a zero-numbered probe and skips the unload code when adding a pocket', () => {
        const slots = with_new_slot(with_new_slot([]));
        const selection = { numbers: { slot_1: 0, removed: 3 }, unload: 1 };
        expect(resized_selection(selection, slots)).toEqual({ numbers: { slot_1: 0, slot_2: 2 }, unload: 1 });
        expect(selection.numbers.removed).toBe(3);
    });

    it('numbers new slots freely and keeps assigned tools when laid out', () => {
        const one = with_new_slot([]);
        expect(one[0]?.slot_id).toBe('slot_1');
        const holding = [{ ...one[0]!, tool_id: 'endmill_6', occupied: true }];
        const places = [0, 40, 80].map(x => ({ position_mm: [x, 0, 0] as [number, number, number], orientation_deg: [0, 0, 0] as [number, number, number] }));
        const next = laid_out(holding, places);
        expect(next.map(slot => slot.slot_id)).toEqual(['slot_1', 'slot_2', 'slot_3']);
        expect(next[0]).toMatchObject({ tool_id: 'endmill_6', position_mm: [0, 0, 0] });
        expect(next[2]?.position_mm).toEqual([80, 0, 0]);
    });
});

describe('tool changer pins', () => {
    it('stores the drawbar and tool-present pins as ordinary pin fields that patch and undo', () => {
        const fields = DEVICE_FIELDS.tool_changer;
        expect(fields.map(item => item.path)).toEqual(expect.arrayContaining(['drawbar_pin', 'tool_present_input']));
        const one = added(machine(), 'tool_changer');
        const changer = devices_of(one, 'tool_changer')[0];
        expect(changer).toBeDefined();
        const base = changer!.path;
        const result = apply_patches({
            document: one,
            patches: [
                { op: 'set', path: `${base}/drawbar_pin`, value: 'PG6' },
                { op: 'set', path: `${base}/tool_present_input`, value: 'PG7' },
            ],
        });
        if (!result.is_ok) throw new Error(result.error);
        const stored = result.document.peripherals.find(item => item.type === 'tool_changer') as unknown as Record<string, unknown>;
        expect(stored.drawbar_pin).toBe('PG6');
        expect(stored.tool_present_input).toBe('PG7');
    });
});
