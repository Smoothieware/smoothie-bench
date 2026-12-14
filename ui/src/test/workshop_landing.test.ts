import { rotated_extent } from '../workshop/pile';
import { describe, expect, it } from 'vitest';
import type { Item, Location, ShopEntry } from '@shared-types/generated';
import { land_on_top, rest_on } from '../workshop/landing';
import type { Landing, LandingWorld } from '../workshop/landing';
import { follow_moves } from '../workshop/group_move';

const entry = (id: string, size_mm: [number, number, number], shape = 'box'): ShopEntry =>
    ({ id, size_mm, visual: { shape }, allowed: { surface: true, wall: false, drawer: true }, mass_g: 100, machine: null }) as unknown as ShopEntry;
const item = (item_id: string, catalogue_id: string, x_mm: number, y_mm: number, stacked_on: string | null = null): Item =>
    ({ item_id, catalogue_id, name: item_id, location: { surface: { slot: 'a', x_mm, y_mm, yaw_deg: 0, stacked_on } } }) as unknown as Item;
const ENTRIES = new Map([entry('block', [100, 100, 40]), entry('big', [200, 200, 30]), entry('cone', [60, 60, 90], 'cone')].map(e => [e.id, e]));

function world(...items: Item[]): LandingWorld {
    return {
        frames: [{ slot_id: 'a', left_x: 0, width: 1.2, depth: 0.7, height: 0.9, leg_m: 0, wall_columns: 40, wall_rows: 30, drawers: 3 }] as unknown as LandingWorld['frames'],
        items: Object.fromEntries(items.map(i => [i.item_id, i])),
        entry_of: id => ENTRIES.get(id),
    };
}
const surface = (landing: Landing | null) => (landing?.to as Extract<Location, { surface: unknown }>).surface;

describe('where a held thing lands', () => {
    it('stays on the top when carried past an edge', () => {
        const landed = land_on_top(world(item('h', 'block', 600, 300)), 'h', 'a', { x: -500, y: 5000 }, 0, false);
        expect(surface(landed)).toMatchObject({ x_mm: 50, y_mm: 650, stacked_on: null });
        expect(landed?.is_ok).toBe(true);
    });
    it('climbs on what is under its middle and slides off what it only clips', () => {
        const w = world(item('h', 'block', 800, 300), item('base', 'big', 300, 300));
        const over = land_on_top(w, 'h', 'a', { x: 320, y: 310 }, 0, false);
        expect(surface(over).stacked_on).toBe('base');
        expect(over?.base_mm).toBe(30);
        const clipped = land_on_top(w, 'h', 'a', { x: 440, y: 300 }, 0, false);
        expect(surface(clipped).stacked_on).toBeNull();
        expect(surface(clipped).x_mm).toBeGreaterThanOrEqual(450);
    });
    it('is never put on a point', () => {
        const landed = land_on_top(world(item('h', 'block', 800, 300), item('tip', 'cone', 300, 300)), 'h', 'a', { x: 300, y: 300 }, 0, false);
        expect(surface(landed).stacked_on).toBeNull();
        expect(Math.hypot(surface(landed).x_mm - 300, surface(landed).y_mm - 300)).toBeGreaterThan(60);
    });
    it('slides beside a machine and never sits on its frame', () => {
        const mill = { ...entry('mill', [400, 400, 300]), kind: 'machine' } as unknown as ShopEntry;
        const w = world(item('h', 'block', 900, 300), item('m', 'mill', 400, 300));
        const landed = land_on_top({ ...w, entry_of: id => (id === 'mill' ? mill : ENTRIES.get(id)) }, 'h', 'a', { x: 400, y: 300 }, 0, false);
        expect(surface(landed).stacked_on).toBeNull();
        expect(landed?.base_mm).toBe(0);
    });
    it('is not set on a support much smaller than itself', () => {
        const w = world(item('h', 'big', 800, 300), item('tiny', 'block', 300, 300));
        expect(surface(land_on_top(w, 'h', 'a', { x: 300, y: 300 }, 0, false)).stacked_on).toBeNull();
    });
    it('keeps what lies on it inside the edges too', () => {
        const w = world(item('h', 'block', 600, 300), item('rider', 'big', 600, 300, 'h'));
        expect(surface(land_on_top(w, 'h', 'a', { x: 0, y: 300 }, 0, false)).x_mm).toBe(100);
    });
    it('gives an arrow-key move the support under the new place', () => {
        const w = world(item('h', 'block', 800, 300), item('base', 'big', 300, 300));
        const to = rest_on(w, 'h', { surface: { slot: 'a', x_mm: 300, y_mm: 300, yaw_deg: 0, stacked_on: null } });
        expect((to as Extract<Location, { surface: unknown }>).surface.stacked_on).toBe('base');
    });
    it('does not let an arrow key climb onto something far too small', () => {
        const w = world(item('h', 'big', 800, 300), item('tiny', 'block', 300, 300));
        const to = rest_on(w, 'h', { surface: { slot: 'a', x_mm: 300, y_mm: 300, yaw_deg: 0, stacked_on: null } });
        expect((to as Extract<Location, { surface: unknown }>).surface.stacked_on).toBeNull();
    });
    it('keeps a turned thing wholly inside the edge it is pushed against', () => {
        const w = world(item('h', 'big', 800, 300));
        for (const yaw of [356, 3, 17, 45]) {
            const to = (land_on_top(w, 'h', 'a', { x: -500, y: -500 }, yaw, false)!.to as Extract<Location, { surface: unknown }>).surface;
            const [wide, deep] = rotated_extent(w.entry_of(w.items.h!.catalogue_id)!.size_mm, yaw);
            expect(to.x_mm - wide / 2).toBeGreaterThanOrEqual(0);
            expect(to.y_mm - deep / 2).toBeGreaterThanOrEqual(0);
        }
    });
    it('does not move twice what already rides on a moved thing', () => {
        const w = world(item('h', 'block', 600, 300), item('rider', 'block', 600, 300, 'h'), item('other', 'block', 200, 300));
        const moves = follow_moves(w.items, 'h', { surface: { slot: 'a', x_mm: 700, y_mm: 300, yaw_deg: 0, stacked_on: null } }, new Set(['h', 'rider', 'other']));
        expect(moves).toHaveLength(1);
    });
});
