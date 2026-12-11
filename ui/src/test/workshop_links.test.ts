import { describe, expect, it } from 'vitest';
import type { Item, Workshop } from '@shared-types/generated';
import { cables, machines, resolve_link, slot_index, wheel_to_distance } from '../workshop/links';

function item(id: string, kind: Item['kind'], slot: string | null): Item {
    return {
        item_id: id, catalogue_id: id, name: id, kind, state: { powered: false }, location: slot === null ? 'trash' : { surface: { slot, x_mm: 0, y_mm: 0, yaw_deg: 0, stacked_on: null } },
    } as unknown as Item;
}
function shop(items: Item[], links: Workshop['links'] = []): Workshop {
    return {
        slots: ['a', 'b', 'c', 'd'].map(slot_id => ({ slot_id, kind: 'workbench', label: slot_id })),
        items: Object.fromEntries(items.map(entry => [entry.item_id, entry])), links,
    } as unknown as Workshop;
}
const machine = (id: string, slot: string | null): Item => item(id, { machine: { machine_id: null, board_ids: [] } }, slot);

describe('device links', () => {
    it('finds the row index of an item', () => {
        expect(slot_index(shop([]), item('x', 'pendant', 'c'))).toBe(2);
        expect(slot_index(shop([]), item('x', 'pendant', null))).toBeNull();
    });
    it('links to the nearest machine, left on a tie', () => {
        const workshop = shop([machine('m1', 'a'), machine('m2', 'c'), item('p', 'pendant', 'b')]);
        expect(resolve_link(workshop, workshop.items['p'] as Item)?.item_id).toBe('m1');
        const near = shop([machine('m1', 'a'), machine('m2', 'c'), item('p', 'pendant', 'c')]);
        expect(resolve_link(near, near.items['p'] as Item)?.item_id).toBe('m2');
    });
    it('prefers a machine that is switched on over a nearer one that is off', () => {
        const workshop = shop([machine('m1', 'a'), machine('m2', 'c'), item('p', 'pendant', 'a')]);
        (workshop.items['m2'] as Item).state.powered = true;
        expect(resolve_link(workshop, workshop.items['p'] as Item)?.item_id).toBe('m2');
    });
    it('honours a pin, and falls back when the pinned machine is gone', () => {
        const link = { device: 'p', target: 'm2', mode: 'pinned' } as Workshop['links'][number];
        const pinned = shop([machine('m1', 'a'), machine('m2', 'd'), item('p', 'pendant', 'a')], [link]);
        expect(resolve_link(pinned, pinned.items['p'] as Item)?.item_id).toBe('m2');
        const gone = shop([machine('m1', 'a'), machine('m2', null), item('p', 'pendant', 'a')], [link]);
        expect(resolve_link(gone, gone.items['p'] as Item)?.item_id).toBe('m1');
    });
    it('has no link without machines and lists cables of wired pendants only', () => {
        const none = shop([item('p', 'pendant', 'a')]);
        expect(resolve_link(none, none.items['p'] as Item)).toBeNull();
        expect(machines(none)).toEqual([]);
        const room = shop([machine('m1', 'a'), item('p1', 'pendant', 'a'), item('p2', 'pendant', 'b')]);
        expect(cables(room, entry => entry.item_id === 'p1')).toEqual([{ pendant_id: 'p1', machine_id: 'm1' }]);
    });
    it('turns wheel clicks into millimetres without float noise', () => {
        expect(wheel_to_distance(3, 0.1)).toBe(0.3);
        expect(wheel_to_distance(-5, 0.01)).toBe(-0.05);
    });
});
