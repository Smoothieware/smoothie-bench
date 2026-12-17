import { describe, expect, it } from 'vitest';

import type { Item } from '@shared-types/generated';
import { abilities_of, command_of, yaw_of } from '../workshop/item_actions';

function item(location: Item['location'], state: Partial<Item['state']> = {}): Item {
    return { item_id: 'i', catalogue_id: 'c', location, state: { powered: false, home: null, ...state } } as unknown as Item;
}
const on_top = item({ surface: { slot: 's', x_mm: 1, y_mm: 2, yaw_deg: 30, stacked_on: null } });

describe('item actions', () => {
    it('turns both ways from where the item points', () => {
        expect(yaw_of(on_top)).toBe(30);
        expect(command_of('left', on_top)).toEqual({ rotate_item: { item_id: 'i', yaw_deg: 25 } });
        expect(command_of('rotate', on_top)).toEqual({ rotate_item: { item_id: 'i', yaw_deg: 35 } });
        expect(command_of('rotate_eighth', on_top)).toEqual({ rotate_item: { item_id: 'i', yaw_deg: 75 } });
        expect(command_of('left_eighth', on_top)).toEqual({ rotate_item: { item_id: 'i', yaw_deg: -15 } });
        expect(command_of('reset_turn', on_top)).toEqual({ rotate_item: { item_id: 'i', yaw_deg: 0 } });
    });
    it('offers putting away and pinning only for loose things', () => {
        expect(abilities_of(on_top, [])).toMatchObject({ can_put_away: true, can_pin: true, is_pinned: false, can_duplicate: false });
        expect(abilities_of(item('trash'), [])).toMatchObject({ can_put_away: false, can_pin: false, can_turn: false });
    });
    it('toggles the pinned home and leaves screen actions to the page', () => {
        expect(command_of('pin', item(on_top.location, { home: on_top.location }))).toEqual({ pin_home: { item_id: 'i', is_pinned: false } });
        expect(command_of('info', on_top)).toBeNull();
    });
});
