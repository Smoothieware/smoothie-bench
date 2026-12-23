import { describe, expect, it } from 'vitest';
import type { Item, ShopEntry } from '@shared-types/generated';
import { note_active_tool, spindle_item } from '../workshop/spindle_contents';

const item = (item_id: string, mount: unknown): Item => ({ item_id, catalogue_id: item_id, location: { on_machine: { machine: 'mill', mount } } }) as unknown as Item;
const entry_of = (id: string): ShopEntry => ({ id, sim_tool: `sim_${id}` }) as unknown as ShopEntry;

describe('what a spindle holds', () => {
    const rack = [item('probe', { changer_slot: { n: 1 } }), item('ball', { changer_slot: { n: 2 } })];

    it('is the rack tool the changer has loaded', () => {
        note_active_tool('mill', 'sim_ball');
        expect(spindle_item(rack, entry_of, 'mill')?.item_id).toBe('ball');
        note_active_tool('mill', null);
        expect(spindle_item(rack, entry_of, 'mill')).toBeNull();
    });

    it('selects the called slot when two cutters share a tool model', () => {
        const spare = { ...item('spare', { changer_slot: { n: 3 } }), catalogue_id: 'ball' };
        note_active_tool('mill', 'sim_ball');
        expect(spindle_item([...rack, spare], entry_of, 'mill')).toBeNull();
        note_active_tool('mill', 'sim_ball', 4);
        expect(spindle_item([...rack, spare], entry_of, 'mill')).toBeNull();
        note_active_tool('mill', 'sim_ball', 3);
        expect(spindle_item([...rack, spare], entry_of, 'mill')?.item_id).toBe('spare');
        note_active_tool('mill', null);
        expect(spindle_item(rack, () => ({ sim_tool: null }) as ShopEntry, 'mill')).toBeNull();
    });

    it('uses the reported purchase over the home order and never substitutes an identical cutter', () => {
        const spare = { ...item('spare', { changer_slot: { n: 3 } }), catalogue_id: 'ball' };
        const assembly = { assembly_id: 'assembly:spare', workshop_item_id: 'spare', tool_id: 'sim_ball',
            changer_id: 'atc', spindle_id: 'spindle', slot_id: 'third', owner: 'spindle' as const };
        note_active_tool('mill', 'sim_ball', 2, [assembly]);
        expect(spindle_item([...rack, spare], entry_of, 'mill')).toBe(spare);
        expect(spindle_item(rack, entry_of, 'mill')).toBeNull();
        note_active_tool('mill', null, null, [{ ...assembly, owner: 'pocket' }]);
        expect(spindle_item([...rack, spare], entry_of, 'mill')).toBeNull();
        note_active_tool('mill', null);
    });

    it('is the hand-fitted tool when there is one', () => {
        note_active_tool('mill', 'sim_ball');
        expect(spindle_item([...rack, item('drill', 'tool_mount')], entry_of, 'mill')?.item_id).toBe('drill');
        note_active_tool('mill', null);
    });
});
