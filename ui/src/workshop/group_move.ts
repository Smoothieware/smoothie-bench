import type { Item, Location, WorkshopCommand } from '@shared-types/generated';
import { is_above } from './pile';

/** Moves for the rest of a selection when one of them is dragged on a bench top: they keep their places relative to it. */
export function follow_moves(items: Record<string, Item | undefined>, dragged_id: string, to: Location, group: ReadonlySet<string>): WorkshopCommand[] {
    const from = items[dragged_id]?.location;
    if (!group.has(dragged_id) || from === undefined || typeof from === 'string' || typeof to === 'string' || !('surface' in from) || !('surface' in to)) return [];
    const dx = to.surface.x_mm - from.surface.x_mm;
    const dy = to.surface.y_mm - from.surface.y_mm;
    return [...group].flatMap(item_id => {
        const location = items[item_id]?.location;
        // What lies on a thing that moves goes with it by itself.
        if (item_id !== dragged_id && [...group, dragged_id].some(base => is_above(items, item_id, base))) return [];
        if (item_id === dragged_id || location === undefined || typeof location === 'string' || !('surface' in location)) return [];
        const { surface } = location;
        return [{ move_item: { item_id, to: { surface: { ...surface, slot: to.surface.slot, x_mm: surface.x_mm + dx, y_mm: surface.y_mm + dy, stacked_on: null } } } }];
    });
}
