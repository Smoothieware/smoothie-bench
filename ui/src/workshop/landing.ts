/**
 * Where a held thing comes to rest. The same placement rules as the server (bench_workshop `rules`), used to
 * find the nearest place it will accept, so that what the room shows while dragging is what a release does.
 */
import type { HangerKind, Item, Location, ShopEntry } from '@shared-types/generated';
import type { BenchFrame } from '../three/workshop/workshop_layout';
import { base_mm, is_above, rotated_extent } from './pile';
import type { EntryOf, Items } from './pile';

export interface LandingWorld {
    frames: readonly BenchFrame[];
    items: Items;
    entry_of: EntryOf;
    /** An open laptop holds nothing up. */
    is_lid_open?: (item_id: string) => boolean;
}

export interface Landing {
    to: Location;
    is_ok: boolean;
    /** Why it cannot go there, for a notice. */
    reason: string | null;
    /** Height of the underside above the bench top. */
    base_mm: number;
}

/** Centre and half sizes of a footprint. */
interface Area { x: number; y: number; hw: number; hd: number }

/** Kept between neighbours so rounding never makes them overlap. */
const GAP_MM = 0.5;
const GRID_MM = 50;
/** A support has at least this share of the area of what is put on it. */
const SUPPORT_SHARE = 0.3;
const DRAWER_GRID_MM = 10;
const WALL_PITCH_MM = 20;
const WALL_GRAMS_PER_CELL = 400;
const POINTED_SHAPES = new Set(['cone', 'sphere', 'rod']);

const overlaps = (a: Area, b: Area): boolean => Math.abs(a.x - b.x) < a.hw + b.hw && Math.abs(a.y - b.y) < a.hd + b.hd;
const covers = (area: Area, x: number, y: number): boolean => Math.abs(x - area.x) <= area.hw && Math.abs(y - area.y) <= area.hd;
const clamp = (value: number, low: number, high: number): number => Math.max(low, Math.min(high, value));
const round = (value: number): number => Math.round(value * 10) / 10;

interface Neighbour extends Area { id: string; top: number; base: number; is_flat: boolean }

/** Whether a thing with this footprint rests on `support`: its middle is over it, and it is big enough to carry it. */
const carries = (support: Neighbour, held: Area): boolean => covers(support, held.x, held.y) && support.hw * support.hd >= SUPPORT_SHARE * held.hw * held.hd;

function neighbours(world: LandingWorld, held_id: string, slot: string): Neighbour[] {
    return Object.values(world.items).flatMap((item): Neighbour[] => {
        const location = item?.location;
        if (item === undefined || location === undefined || typeof location === 'string' || !('surface' in location) || location.surface.slot !== slot) return [];
        if (item.item_id === held_id || is_above(world.items, item.item_id, held_id)) return [];
        const entry = world.entry_of(item.catalogue_id);
        if (entry === undefined) return [];
        const [w, d] = rotated_extent(entry.size_mm, location.surface.yaw_deg);
        const base = base_mm(world.items, world.entry_of, item.item_id);
        // A machine's box is mostly air under its frame: nothing is set down on it.
        const is_flat = entry.kind !== 'machine' && !POINTED_SHAPES.has(entry.visual.shape) && world.is_lid_open?.(item.item_id) !== true;
        return [{ id: item.item_id, x: location.surface.x_mm, y: location.surface.y_mm, hw: w / 2, hd: d / 2, base, top: base + entry.size_mm[2], is_flat }];
    });
}

/** The held thing's footprint and the reach of its whole pile from its centre, turned to `yaw_deg`. */
function held_extent(world: LandingWorld, held: Item, entry: ShopEntry, yaw_deg: number): { own: [number, number]; left: number; right: number; front: number; back: number } {
    const own = rotated_extent(entry.size_mm, yaw_deg);
    let [left, right, front, back] = [own[0] / 2, own[0] / 2, own[1] / 2, own[1] / 2];
    const from = held.location;
    if (typeof from !== 'string' && 'surface' in from) {
        const turn = ((yaw_deg - from.surface.yaw_deg) * Math.PI) / 180;
        for (const id of Object.keys(world.items)) {
            const rider = world.items[id];
            const at = rider?.location;
            if (rider === undefined || at === undefined || typeof at === 'string' || !('surface' in at) || !is_above(world.items, id, held.item_id)) continue;
            const size = world.entry_of(rider.catalogue_id)?.size_mm;
            if (size === undefined) continue;
            const [dx, dy] = [at.surface.x_mm - from.surface.x_mm, at.surface.y_mm - from.surface.y_mm];
            const x = dx * Math.cos(turn) + dy * Math.sin(turn);
            const y = dy * Math.cos(turn) - dx * Math.sin(turn);
            const [w, d] = rotated_extent(size, at.surface.yaw_deg + yaw_deg - from.surface.yaw_deg);
            left = Math.max(left, w / 2 - x);
            right = Math.max(right, w / 2 + x);
            front = Math.max(front, d / 2 - y);
            back = Math.max(back, d / 2 + y);
        }
    }
    return { own, left, right, front, back };
}

/** The free spot nearest to `want`: flush against the things around it, kept inside the limits. */
function nearest_free(want: { x: number; y: number }, half: { hw: number; hd: number }, others: readonly Area[], limit: { x0: number; x1: number; y0: number; y1: number }): { x: number; y: number } | null {
    const xs = [want.x, ...others.flatMap(o => [o.x - o.hw - half.hw - GAP_MM, o.x + o.hw + half.hw + GAP_MM])];
    const ys = [want.y, ...others.flatMap(o => [o.y - o.hd - half.hd - GAP_MM, o.y + o.hd + half.hd + GAP_MM])];
    let best: { x: number; y: number; far: number } | null = null;
    for (const raw_x of xs) {
        for (const raw_y of ys) {
            const x = clamp(raw_x, limit.x0, limit.x1);
            const y = clamp(raw_y, limit.y0, limit.y1);
            const far = Math.hypot(x - want.x, y - want.y);
            if (best !== null && far >= best.far) continue;
            if (others.some(other => overlaps({ x, y, ...half }, other))) continue;
            best = { x, y, far };
        }
    }
    return best;
}

/**
 * On a bench or table top, wanted at `x`, `y` millimetres from its left and front edges. It stays within the
 * edges, lies on what is under its middle, and is nudged beside what it would only clip.
 */
export function land_on_top(world: LandingWorld, held_id: string, slot: string, want: { x: number; y: number }, yaw_deg: number, is_grid_on: boolean): Landing | null {
    const held = world.items[held_id];
    const frame = world.frames.find(candidate => candidate.slot_id === slot);
    const entry = held === undefined ? undefined : world.entry_of(held.catalogue_id);
    if (held === undefined || frame === undefined || entry === undefined) return null;
    const [top_w, top_d] = [frame.width * 1000, frame.depth * 1000];
    const extent = held_extent(world, held, entry, yaw_deg);
    const place = (x: number, y: number, support: string | null): Location => ({ surface: { slot, x_mm: round(x), y_mm: round(y), yaw_deg, stacked_on: support } });
    // Drawn above whatever is there, never through it.
    const refused = (reason: string): Landing => {
        const area = { x: want.x, y: want.y, hw: extent.own[0] / 2, hd: extent.own[1] / 2 };
        const base = Math.max(0, ...neighbours(world, held_id, slot).filter(other => overlaps(area, other)).map(other => other.top));
        return { to: place(want.x, want.y, null), is_ok: false, reason, base_mm: base };
    };
    // A machine table has no pegboard and takes only its own machine.
    const stand_owner = frame.leg_m > 0 && !(typeof held.location !== 'string' && 'surface' in held.location && held.location.surface.slot === slot);
    if (stand_owner) return refused('A machine table holds only its machine.');
    if (frame.leg_m === 0 && !entry.allowed.surface) return refused(`${held.name} cannot stand on a bench.`);
    if (frame.leg_m === 0 && entry.machine?.class === 'standalone') return refused(`${held.name} needs a standalone place.`);
    if (extent.left + extent.right > top_w || extent.front + extent.back > top_d) return refused(`${held.name} is too big for this top.`);

    // Positions are kept to 0.1 mm, so the limits round inwards: a turned thing never ends a hair past the edge.
    const [up, down] = [(mm: number): number => Math.ceil(mm * 10) / 10, (mm: number): number => Math.floor(mm * 10) / 10];
    const limit = { x0: up(extent.left), x1: down(top_w - extent.right), y0: up(extent.front), y1: down(top_d - extent.back) };
    const snap = (value: number): number => (is_grid_on ? Math.round(value / GRID_MM) * GRID_MM : value);
    const wanted = { x: clamp(snap(want.x), limit.x0, limit.x1), y: clamp(snap(want.y), limit.y0, limit.y1) };
    const half = { hw: extent.own[0] / 2, hd: extent.own[1] / 2 };
    const others = neighbours(world, held_id, slot);
    const under = (x: number, y: number): Neighbour[] => others.filter(other => overlaps({ x, y, ...half }, other));
    const highest = (list: Neighbour[]): Neighbour | undefined => list.reduce<Neighbour | undefined>((best, o) => (best === undefined || o.top > best.top ? o : best), undefined);

    const beneath = under(wanted.x, wanted.y);
    const top = highest(beneath);
    if (top === undefined) return { to: place(wanted.x, wanted.y, null), is_ok: true, reason: null, base_mm: 0 };
    // It climbs on when its middle is over something big enough to carry it; a clipped edge, or a thing much
    // smaller than itself, slides it aside.
    const is_meant = beneath.some(o => carries(o, { ...wanted, ...half }));
    const stacked: Landing = { to: place(wanted.x, wanted.y, top.id), is_ok: true, reason: null, base_mm: top.top };
    if (is_meant && top.is_flat) return stacked;
    const beside = nearest_free(wanted, half, others, limit);
    if (beside !== null) return { to: place(beside.x, beside.y, null), is_ok: true, reason: null, base_mm: 0 };
    return top.is_flat ? stacked : refused('There is no room there.');
}

/** What an item at a bench-top place would be lying on: the highest thing under it (for arrow-key moves). */
export function rest_on(world: LandingWorld, item_id: string, to: Location): Location {
    if (typeof to === 'string' || !('surface' in to)) return to;
    const held = world.items[item_id];
    const size = held === undefined ? undefined : world.entry_of(held.catalogue_id)?.size_mm;
    if (size === undefined) return to;
    const [w, d] = rotated_extent(size, to.surface.yaw_deg);
    const area = { x: to.surface.x_mm, y: to.surface.y_mm, hw: w / 2, hd: d / 2 };
    const beneath = neighbours(world, item_id, to.surface.slot).filter(other => overlaps(area, other));
    const top = beneath.reduce<Neighbour | null>((best, o) => (best === null || o.top > best.top ? o : best), null);
    // Where nothing under it could carry it, it stays unsupported and the server says why it cannot go there.
    const is_carried = top !== null && top.is_flat && beneath.some(o => carries(o, area));
    return { surface: { ...to.surface, stacked_on: is_carried ? top.id : null } };
}

function wall_cells(size_mm: readonly [number, number, number]): [number, number] {
    const cells = (mm: number): number => Math.max(1, Math.ceil(mm / WALL_PITCH_MM));
    return [cells(size_mm[0]), cells(Math.max(size_mm[2], size_mm[1]))];
}

/** On the pegboard, with its top-left hole wanted at `column`, `row`: the nearest free holes. */
export function land_on_wall(world: LandingWorld, held_id: string, slot: string, want: { column: number; row: number }, hanger: HangerKind): Landing | null {
    const held = world.items[held_id];
    const frame = world.frames.find(candidate => candidate.slot_id === slot);
    const entry = held === undefined ? undefined : world.entry_of(held.catalogue_id);
    if (held === undefined || frame === undefined || entry === undefined || !entry.allowed.wall) return null;
    const [cw, ch] = wall_cells(entry.size_mm);
    const at = (column: number, row: number): Location => ({ wall: { slot, column, row, hanger } });
    if (cw > frame.wall_columns || ch > frame.wall_rows) return { to: at(0, 0), is_ok: false, reason: `${held.name} is too big for the pegboard.`, base_mm: 0 };
    if (entry.mass_g > cw * WALL_GRAMS_PER_CELL) return { to: at(0, 0), is_ok: false, reason: `The hooks cannot carry ${held.name}.`, base_mm: 0 };
    const taken = Object.values(world.items).flatMap(item => {
        const location = item?.location;
        if (item === undefined || item.item_id === held_id || location === undefined || typeof location === 'string' || !('wall' in location) || location.wall.slot !== slot) return [];
        const size = world.entry_of(item.catalogue_id)?.size_mm;
        return size === undefined ? [] : [{ column: location.wall.column, row: location.wall.row, cells: wall_cells(size) }];
    });
    const is_free = (column: number, row: number): boolean => !taken.some(o => column < o.column + o.cells[0] && o.column < column + cw && row < o.row + o.cells[1] && o.row < row + ch);
    let best: { column: number; row: number; far: number } | null = null;
    for (let row = 0; row <= frame.wall_rows - ch; row += 1) {
        for (let column = 0; column <= frame.wall_columns - cw; column += 1) {
            const far = Math.hypot(column - want.column, row - want.row);
            if ((best === null || far < best.far) && is_free(column, row)) best = { column, row, far };
        }
    }
    if (best === null) return { to: at(0, 0), is_ok: false, reason: 'The pegboard is full.', base_mm: 0 };
    return { to: at(best.column, best.row), is_ok: true, reason: null, base_mm: 0 };
}

/** In the pulled-out drawer, wanted at `x`, `y` millimetres from its left and front: the nearest free spot. */
export function land_in_drawer(world: LandingWorld, held_id: string, slot: string, drawer: number, inner_mm: { x: number; y: number }, want: { x: number; y: number }, yaw_deg: number): Landing | null {
    const held = world.items[held_id];
    const entry = held === undefined ? undefined : world.entry_of(held.catalogue_id);
    if (held === undefined || entry === undefined || !entry.allowed.drawer) return null;
    const place = (x: number, y: number): Location => ({ drawer: { slot, drawer, x_mm: x, y_mm: y, yaw_deg } });
    const [w, d] = [entry.size_mm[0], entry.size_mm[1]];
    if (w > inner_mm.x || d > inner_mm.y) return { to: place(want.x, want.y), is_ok: false, reason: `${held.name} is larger than the drawer.`, base_mm: 0 };
    const others = Object.values(world.items).flatMap((item): Area[] => {
        const location = item?.location;
        if (item === undefined || item.item_id === held_id || location === undefined || typeof location === 'string' || !('drawer' in location)) return [];
        if (location.drawer.slot !== slot || location.drawer.drawer !== drawer) return [];
        const size = world.entry_of(item.catalogue_id)?.size_mm;
        return size === undefined ? [] : [{ x: location.drawer.x_mm, y: location.drawer.y_mm, hw: size[0] / 2, hd: size[1] / 2 }];
    });
    // The server rounds drawer places to its grid, so only grid points are offered.
    const up = (value: number): number => Math.ceil(value / DRAWER_GRID_MM) * DRAWER_GRID_MM;
    const down = (value: number): number => Math.floor(value / DRAWER_GRID_MM) * DRAWER_GRID_MM;
    let best: { x: number; y: number; far: number } | null = null;
    for (let y = up(d / 2); y <= down(inner_mm.y - d / 2); y += DRAWER_GRID_MM) {
        for (let x = up(w / 2); x <= down(inner_mm.x - w / 2); x += DRAWER_GRID_MM) {
            const far = Math.hypot(x - want.x, y - want.y);
            if ((best === null || far < best.far) && !others.some(o => overlaps({ x, y, hw: w / 2, hd: d / 2 }, o))) best = { x, y, far };
        }
    }
    if (best === null) return { to: place(want.x, want.y), is_ok: false, reason: 'The drawer is full there.', base_mm: 0 };
    return { to: place(best.x, best.y), is_ok: true, reason: null, base_mm: 0 };
}
