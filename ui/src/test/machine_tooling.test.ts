import { describe, expect, it } from 'vitest';
import type { MachineDefinition, ShopEntry } from '@shared-types/generated';
import { pocket_note, tooling_change } from '../workshop/machine_tooling';

const definition = (): MachineDefinition => ({
    axes: [{ axis_id: 'x', min: 0, max: 300 }, { axis_id: 'y', min: 0, max: 300 }],
    peripherals: [{ type: 'tool_changer', slots: [{ slot_id: 't1', tool_id: null, occupied: false }, { slot_id: 't2', tool_id: null, occupied: false }] }],
    probes: [{ probe_id: 'touch_probe', input: 'probe' }],
    tree: { links: [{ attachments: [{ workpiece_mount: { offset: { translation: [0, 0, -100] } } }] }] },
}) as unknown as MachineDefinition;
const entry = (tags: string[], sim_tool: string | null = null): ShopEntry => ({ name: 'Thing', tags, sim_tool, size_mm: [40, 40, 40] }) as unknown as ShopEntry;
const bed = { work_area: { x_mm: 321.5, y_mm: 264.5, yaw_deg: 0 } };

describe('tooling_change', () => {
    it('reports the saved pocket without changing it or assigning a selection by index', () => {
        const made = definition();
        const rack = made.peripherals[0];
        if (rack?.type !== 'tool_changer') throw new Error('fixture missing rack');
        const slot = rack.slots[1]!;
        const input = { definition: made, entry: entry([], 'ball_5mm_2f'), number: 2 };
        expect(pocket_note(input)).toBe('Rack slot 2 is empty.');
        expect(slot.occupied).toBe(false);
        Object.assign(slot, { occupied: true, tool_id: 'ball_5mm_2f', slot_id: 't7' });
        expect(pocket_note(input)).toBe('Thing is in rack slot 2 (T7).');
        slot.slot_id = 'spare';
        expect(pocket_note(input)).toBe('Thing is in rack slot 2.');
        rack.selection = { numbers: { t1: 1, spare: 0 }, unload: -1 };
        expect(pocket_note(input)).toBe('Thing is in rack slot 2 (T0).');
        slot.tool_id = 'other';
        expect(pocket_note(input)).toBeNull();
        expect(slot.tool_id).toBe('other');
    });

    it('measures the mounted cutter from the fork holder collet face', () => {
        const made = definition();
        const rack = made.peripherals[0];
        if (rack?.type !== 'tool_changer') throw new Error('fixture missing rack');
        rack.fork = { escape_mm: 35, withdraw_mm: 49, axial_mm: 0.1 };
        tooling_change(made, entry(['tool_setter']), bed, [643, 709, 748], true);
        expect(made.probes.at(-1)?.tool_length_gauge_offset_mm).toBe(-30);
    });

    it('stands the height sensor where it was put, on the probe input, and removes it again', () => {
        const made = definition();
        tooling_change(made, entry(['tool_setter']), bed, [643, 709, 748], true);
        expect(made.probes.at(-1)).toMatchObject({ probe_id: 'tool_setter', kind: 'tool_setter', input: 'probe' });
        expect(made.probes.at(-1)?.tool_length_gauge_offset_mm).toBeUndefined();
        expect(made.probes.at(-1)?.tip).toEqual({ cylinder: { radius: 8, height: 4 } });
        expect(made.tree.links[0]!.attachments.at(-1)).toMatchObject({ probe_tip: { offset: { translation: [150, 60, -62] } } });
        tooling_change(made, entry(['tool_setter']), bed, [643, 709, 748], false);
        expect(made.probes).toHaveLength(1);
        expect(made.tree.links[0]!.attachments).toHaveLength(1);
    });
});
