import type { Item, Location, WorkshopCommand } from '@shared-types/generated';
import { BENCH_MASS_LIMIT_G } from './landing';
import type { LandingWorld } from './landing';
import { base_mm, is_above, riders, rotated_extent, yaw_axes } from './pile';

/** Moves for the rest of a selection when one of them is dragged on a bench top: they keep their places relative to it. */
export function follow_moves(items: Record<string, Item | undefined>, dragged_id: string, to: Location, group: ReadonlySet<string>): WorkshopCommand[] {
    const from = items[dragged_id]?.location;
    if (!group.has(dragged_id) || from === undefined || typeof from === 'string' || typeof to === 'string' || !('surface' in from) || !('surface' in to)) return [];
    const turn = to.surface.yaw_deg - from.surface.yaw_deg;
    const { sin, cos } = yaw_axes(turn);
    const round = (n: number): number => Math.round(n * 10) / 10;
    return [...group].sort().flatMap(item_id => {
        const location = items[item_id]?.location;
        // What lies on a thing that moves goes with it by itself.
        if (item_id !== dragged_id && [...group, dragged_id].some(base => is_above(items, item_id, base))) return [];
        if (item_id === dragged_id || location === undefined || typeof location === 'string' || !('surface' in location)) return [];
        const { surface } = location;
        if (surface.slot !== from.surface.slot) return [];
        const dx = surface.x_mm - from.surface.x_mm, dy = surface.y_mm - from.surface.y_mm;
        return [{ move_item: { item_id, to: { surface: {
            slot: to.surface.slot, x_mm: round(to.surface.x_mm + dx * cos + dy * sin),
            y_mm: round(to.surface.y_mm + dy * cos - dx * sin),
            yaw_deg: ((surface.yaw_deg + turn) % 360 + 360) % 360, stacked_on: null,
        } } } }];
    });
}

type Root = [string, Location, Location];
export interface PlacementProposal {
    serial: number;
    receiver: string;
    revision: number;
    sources: [string, string][];
    descendants: string[];
    base_mm: number;
    latches: string[];
    roots: Root[];
    reason: string | null;
}

/** Preserve the previewed locations and command shape without re-reading selection at release. */
export function placement_command(proposal: PlacementProposal): WorkshopCommand {
    const { roots } = proposal;
    const [item_id, , to] = roots[0]!;
    return roots.length === 1 ? { move_item: { item_id, to } } : { move_formation: { roots } };
}

/** Check the final formation, never the positions being vacated. */
export function formation_reason(world: LandingWorld, roots: Root[]): string | null {
    if (roots.length < 2) return null;
    const placed: { x: number; y: number; w: number; d: number; base: number; top: number }[] = [];
    const moving = new Set(roots.flatMap(([id]) => [id, ...riders(world.items, id)]));
    for (const [root, from, to] of roots) {
        if (typeof from === 'string' || !('surface' in from) || typeof to === 'string' || !('surface' in to))
            return 'Move the group onto one bench';
        const { slot, stacked_on } = to.surface;
        if (stacked_on) return 'Move the group onto a clear bench';
        const frame = world.frames.find(f => f.slot_id === slot);
        const turn = to.surface.yaw_deg - from.surface.yaw_deg;
        const { sin, cos } = yaw_axes(turn);
        const support_height = base_mm(world.items, world.entry_of, root);
        for (const id of [root, ...riders(world.items, root).sort()]) {
            const item = world.items[id];
            const entry = world.entry_of(item?.catalogue_id ?? '');
            if (!item || !entry || typeof item.location === 'string' || !('surface' in item.location)) return 'Placement changed';
            const original = item.location.surface;
            const dx = original.x_mm - from.surface.x_mm, dy = original.y_mm - from.surface.y_mm;
            const x = to.surface.x_mm + dx * cos + dy * sin, y = to.surface.y_mm + dy * cos - dx * sin;
            const [w, d] = rotated_extent(entry.size_mm, original.yaw_deg + turn);
            if (!frame || x < w / 2 || y < d / 2 || x + w / 2 > frame.width * 1000 || y + d / 2 > frame.depth * 1000)
                return 'Move ' + item.name + ' inside the bench edge';
            if (frame.leg_m > 0 || !entry.allowed.surface || entry.mass_g > BENCH_MASS_LIMIT_G || entry.machine?.class === 'standalone') return item.name + ' needs its own table';
            if (item.state.powered && (item.kind === 'computer' || typeof item.kind !== 'string')) return 'Switch off ' + item.name;
            const base = base_mm(world.items, world.entry_of, id) - support_height;
            const top = base + entry.size_mm[2];
            const overlaps = (o: typeof placed[number]): boolean => base < o.top - 1e-6 && o.base < top - 1e-6 &&
                Math.abs(o.x - x) * 2 < w + o.w && Math.abs(o.y - y) * 2 < d + o.d;
            if (placed.some(overlaps)) return item.name + ' overlaps the selection';
            for (const other of Object.values(world.items)) {
                if (!other || moving.has(other.item_id)) continue;
                const loc = other.location;
                if (typeof loc === 'string' || !('surface' in loc) || loc.surface.slot !== slot) continue;
                const size = world.entry_of(other.catalogue_id)?.size_mm;
                if (!size) continue;
                const [ow, od] = rotated_extent(size, loc.surface.yaw_deg);
                const bottom = base_mm(world.items, world.entry_of, other.item_id);
                if (overlaps({ x: loc.surface.x_mm, y: loc.surface.y_mm, w: ow, d: od, base: bottom, top: bottom + size[2] }))
                    return item.name + ' overlaps ' + other.name;
            }
            placed.push({ x, y, w, d, base, top });
        }
    }
    return null;
}
