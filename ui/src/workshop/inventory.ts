// Ours
import type { Location, Workshop } from '@shared-types/generated';

/** A sentence for where an item is, using the bench labels the player sees. */
export function describe_location(location: Location, workshop: Workshop | null): string {
    const bench = (slot: string): string => workshop?.slots.find(candidate => candidate.slot_id === slot)?.label ?? slot;
    if (location === 'trash') return 'In the trash';
    if ('surface' in location) return `On ${bench(location.surface.slot)}`;
    if ('wall' in location) return `On the pegboard of ${bench(location.wall.slot)}`;
    if ('drawer' in location) return `In drawer ${location.drawer.drawer + 1} of ${bench(location.drawer.slot)}`;
    if ('floor' in location) return 'On the floor';
    if ('on_machine' in location) return 'Mounted on a machine';
    return 'Inside something';
}

/** Which bench and camera level show an item, or null when it cannot be looked at (trash, floor, inside something). */
export function focus_for(location: Location, workshop: Workshop | null): { bench_index: number; level: 'surface' | 'wall' | 'drawers' } | null {
    const slots = workshop?.slots ?? [];
    const index_of = (slot: string): number => slots.findIndex(candidate => candidate.slot_id === slot);
    if (location === 'trash' || 'floor' in location || 'inside' in location || 'on_machine' in location) return null;
    const [slot, level] = 'surface' in location ? [location.surface.slot, 'surface' as const] : 'wall' in location ? [location.wall.slot, 'wall' as const] : [location.drawer.slot, 'drawers' as const];
    const bench_index = index_of(slot);
    return bench_index < 0 ? null : { bench_index, level };
}
