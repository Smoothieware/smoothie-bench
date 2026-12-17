import { rotated_extent } from '../workshop/pile';
import { describe, expect, it } from 'vitest';
import type { Item, Location, ShopEntry } from '@shared-types/generated';
import { land_in_drawer, land_on_top, land_on_wall, rest_on, ReceiverCache } from '../workshop/landing';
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

describe('receiver limits', () => {
    it('admits exactly 30 percent support, rejects 29 percent and an open lid', () => {
        const room = world(item('h', 'block', 600, 300), item('base', 'case', 300, 300));
        const land = () => land_on_top(room, 'h', 'a', { x: 300, y: 300 }, 0, false);
        room.scale = { x: 2, y: 2 };
        for (const width of [29, 30]) {
            room.entry_of = id => id === 'case' ? entry('case', [width, 100, 25]) : ENTRIES.get(id);
            expect(land()?.is_ok).toBe(width === 30);
        }
        room.is_lid_open = () => true;
        expect(land()?.reason).toBe('Close the laptop first');
    });
    it('keeps the last legal peg, excludes its own hooks and refuses one extra gram', () => {
        const tool = entry('tool', [60, 40, 20]);
        tool.allowed.wall = true;
        tool.mass_g = 1200;
        const at = { wall: { slot: 'a', column: 37, row: 28, hanger: 'hook' as const } };
        const room = world({ ...item('held', 'tool', 0, 0), location: at });
        room.entry_of = () => tool;
        room.cache = new ReceiverCache();
        const place = () => land_on_wall(room, 'held', 'a', at.wall, 'hook');
        expect(place()).toMatchObject({ is_ok: true, to: at });
        tool.mass_g++;
        expect(place()?.is_ok).toBe(false);
    });
});

describe('placement parity at receiver boundaries', () => {
    it('preserves shelf brackets and hook types when returning a tool to its cells', () => {
        for (const hanger of ['shelf_bracket', 'hook'] as const) {
            const location = { wall: { slot: 'a', column: 7, row: 3, hanger } };
            const room = world({ ...item('held', 'case', 0, 0), location });
            const tool = entry('case', [100, 40, 20]);
            tool.allowed.wall = true;
            room.entry_of = () => tool;
            expect(land_on_wall(room, 'held', 'a', location.wall, hanger)?.to).toEqual(location);
        }
    });

    it('checks both inward limits, the bench load and the rounded collision pose', () => {
        const room = world(item('held', 'case', 0, 0));
        const tool = entry('case', [100, 40, 20]);
        room.entry_of = () => tool;
        const land = (x: number) => land_on_top(room, 'held', 'a', { x, y: 200 }, 45, false);
        expect(surface(land(49.4)).x_mm).toBe(49.5);
        expect(surface(land(1150.6)).x_mm).toBe(1150.5);
        tool.mass_g = 150_000;
        expect(land(500)?.is_ok).toBe(true);
        tool.mass_g++;
        expect(land(500)?.is_ok).toBe(false);
    });

    it('respects rotated neighbours, full cells and the correction budget at the drawer lip', () => {
        const location = { drawer: { slot: 'a', drawer: 0, x_mm: 130, y_mm: 80, yaw_deg: 90 } };
        const room = world(item('held', 'case', 0, 0), { ...item('other', 'case', 0, 0), location });
        const tool = entry('case', [100, 40, 20]);
        room.entry_of = () => tool;
        room.scale = { x: 2, y: 2 };
        const drop = (x: number, y: number, width = 260) => land_in_drawer(room, 'held', 'a', 0, { x: width, y: 160 }, { x, y }, 90);
        expect(drop(90, 43)).toMatchObject({ is_ok: true, to: { drawer: { x_mm: 90, y_mm: 50 } } });
        expect(drop(130, 80)).toMatchObject({ is_ok: false, reason: 'Move left to a clear space' });
        location.drawer.x_mm = 20;
        expect(drop(20, 80, 40)?.reason).toContain('full');
        expect(drop(20, 80, 39)?.reason).toContain('larger');
    });
});
