/** Things resting on things, as the server's rules see them (bench_workshop `gravity`), in millimetres. */
import type { Item, ShopEntry } from '@shared-types/generated';

export type Items = Record<string, Item | undefined>;
export type EntryOf = (catalogue_id: string) => ShopEntry | undefined;

const MAX_PILE = 32;

function support_of(item: Item | undefined): string | null {
    const location = item?.location;
    return location !== undefined && typeof location !== 'string' && 'surface' in location ? location.surface.stacked_on : null;
}

/** How far above the bench top the underside of an item is. */
export function base_mm(items: Items, entry_of: EntryOf, item_id: string): number {
    let base = 0;
    let below = support_of(items[item_id]);
    for (let depth = 0; depth < MAX_PILE && below !== null; depth += 1) {
        const support = items[below];
        if (support === undefined) break;
        base += entry_of(support.catalogue_id)?.size_mm[2] ?? 0;
        below = support_of(support);
    }
    return base;
}

/** Whether `item_id` rests on `below`, directly or through other things. */
export function is_above(items: Items, item_id: string, below: string): boolean {
    let next = support_of(items[item_id]);
    for (let depth = 0; depth < MAX_PILE && next !== null; depth += 1) {
        if (next === below) return true;
        next = support_of(items[next]);
    }
    return false;
}

/** Everything resting on an item. */
export function riders(items: Items, item_id: string): string[] {
    return Object.keys(items).filter(id => is_above(items, id, item_id));
}

/** Keep exact edge contacts on quarter turns, as in bench_workshop::rules::yaw_axes. */
export function yaw_axes(degrees: number): { sin: number; cos: number } {
    const angle = degrees % 360;
    switch (angle < 0 ? angle + 360 : angle) {
        case 0: return { sin: 0, cos: 1 };
        case 90: return { sin: 1, cos: 0 };
        case 180: return { sin: 0, cos: -1 };
        case 270: return { sin: -1, cos: 0 };
        default: return { sin: Math.sin(angle * Math.PI / 180), cos: Math.cos(angle * Math.PI / 180) };
    }
}

/** Width and depth of a footprint turned by `yaw_deg`. */
export function rotated_extent(size_mm: readonly [number, number, number], yaw_deg: number): [number, number] {
    const axes = yaw_axes(yaw_deg);
    const sin = Math.abs(axes.sin), cos = Math.abs(axes.cos);
    return [size_mm[0] * cos + size_mm[1] * sin, size_mm[0] * sin + size_mm[1] * cos];
}
