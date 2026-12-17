import { describe, expect, it } from 'vitest';
import type { Item } from '@shared-types/generated';
import { in_box } from '../three/workshop/box_select';
import { follow_moves } from '../workshop/group_move';

const at = (x_mm: number, y_mm: number): Item => ({ location: { surface: { slot: 's1', x_mm, y_mm, yaw_deg: 0, stacked_on: null } } }) as unknown as Item;

describe('group selection', () => {
    it('finds points in a box dragged in any direction', () => {
        expect(in_box({ x: 5, y: 5 }, { x: 10, y: 10 }, { x: 0, y: 0 })).toBe(true);
        expect(in_box({ x: 11, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 10 })).toBe(false);
    });
    it('moves the rest of the selection by the same offset, to the same bench', () => {
        const moves = follow_moves({ a: at(100, 100), b: at(300, 200) }, 'a', { surface: { slot: 's2', x_mm: 150, y_mm: 80, yaw_deg: 0, stacked_on: null } }, new Set(['a', 'b']));
        expect(moves).toEqual([{ move_item: { item_id: 'b', to: { surface: { slot: 's2', x_mm: 350, y_mm: 180, yaw_deg: 0, stacked_on: null } } } }]);
        expect(follow_moves({ a: at(0, 0) }, 'a', 'trash', new Set(['a', 'b']))).toEqual([]);
    });
});

it('turns the formation around its lead using clockwise workshop yaw', () => {
    const moves = follow_moves({ a: at(100, 100), b: at(180, 100), c: at(100, 160) }, 'a',
        { surface: { slot: 's2', x_mm: 300, y_mm: 200, yaw_deg: 270, stacked_on: null } }, new Set(['c', 'a', 'b']));
    expect(moves).toMatchObject([
        { move_item: { item_id: 'b', to: { surface: { x_mm: 300, y_mm: 280, yaw_deg: 270 } } } },
        { move_item: { item_id: 'c', to: { surface: { x_mm: 240, y_mm: 200, yaw_deg: 270 } } } },
    ]);
});

it('restores all independent roots after a quarter turn and its inverse', () => {
    const group = new Set(['a', 'b', 'c']);
    const items: Record<string, Item> = { a: at(100, 100), b: at(180, 100), c: at(100, 160) };
    const rotated = { surface: { slot: 's2', x_mm: 300, y_mm: 200, yaw_deg: 270, stacked_on: null } };
    const original = JSON.stringify(items);
    for (const target of [rotated, at(100, 100).location]) {
        const moves = follow_moves(items, 'a', target, group);
        expect(moves).toHaveLength(2);
        items.a!.location = target;
        for (const move of moves) {
            if ('move_item' in move) items[move.move_item.item_id]!.location = move.move_item.to;
        }
    }
    expect(items).toEqual(JSON.parse(original));
});
