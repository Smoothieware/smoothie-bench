import type { Item, Workshop } from '@shared-types/generated';

/** The row index of the bench or table an item stands on, hangs on or lies in; null when it is elsewhere. */
export function slot_index(workshop: Workshop, item: Item): number | null {
    const location = item.location;
    if (typeof location === 'string') return null;
    const slot = 'surface' in location ? location.surface.slot : 'wall' in location ? location.wall.slot : 'drawer' in location ? location.drawer.slot : null;
    if (slot === null) return null;
    const index = workshop.slots.findIndex(candidate => candidate.slot_id === slot);
    return index < 0 ? null : index;
}

/** Predictable keyboard order, including items hung on the wall or put away. */
export function walkable_ids(shop: Workshop | null, items: readonly Item[]): string[] {
    if (!shop) return [];
    return items.flatMap(item => {
        const index = slot_index(shop, item);
        return index === null ? [] : [{ index, item }];
    }).sort((a, b) => a.index - b.index || a.item.name.localeCompare(b.item.name)).map(entry => entry.item.item_id);
}

function is_machine(item: Item): boolean {
    return typeof item.kind !== 'string' && 'machine' in item.kind;
}

/** The machine a thing lies on (a workpiece, vise or tool set on its bed); null when it is not mounted. */
export function mounted_on(item: Item): string | null {
    const location = item.location;
    return typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;
}

/** Every machine in the room, in row order. */
export function machines(workshop: Workshop): Item[] {
    return Object.values(workshop.items)
        .filter((item): item is Item => item !== undefined && is_machine(item) && item.location !== 'trash')
        .sort((a, b) => (slot_index(workshop, a) ?? 99) - (slot_index(workshop, b) ?? 99));
}

/**
 * The machine a computer or pendant controls: the pinned one when the link names one that still exists, otherwise the nearest
 * along the row (ties go to the left), whether or not it is switched on. Null when there is no machine.
 */
export function resolve_link(workshop: Workshop, device: Item): Item | null {
    const all = machines(workshop);
    if (all.length === 0) return null;
    const link = workshop.links.find(candidate => candidate.device === device.item_id);
    if (link !== undefined && link.mode === 'pinned' && link.target !== null) {
        const pinned = all.find(machine => machine.item_id === link.target);
        if (pinned !== undefined) return pinned;
    }
    const here = slot_index(workshop, device);
    if (here === null) return all[0] ?? null;
    let best: Item | null = null;
    let best_distance = Infinity;
    for (const machine of all) {
        const distance = Math.abs((slot_index(workshop, machine) ?? 99) - here);
        if (distance < best_distance) { best = machine; best_distance = distance; }
    }
    return best;
}

/**
 * The pendant within reach of a given machine. Prefer a device on its bench,
 * then one on a neighbouring bench, with a stowed pendant as a fallback.
 */
export function pendant_for(shop: Workshop, host: string): Item | undefined {
    const machine = shop.items[host];
    if (!machine || machine.location === 'trash') return undefined;
    const here = slot_index(shop, machine);
    const rank = (item: Item): number => {
        const index = slot_index(shop, item);
        const drawer = typeof item.location !== 'string' && 'drawer' in item.location;
        return (drawer ? shop.slots.length : 0) + (here === null || index === null ? shop.slots.length : Math.abs(here - index));
    };
    return Object.values(shop.items)
        .filter((item): item is Item => !!item && item.kind === 'pendant' && item.location !== 'trash' && resolve_link(shop, item)?.item_id === host)
        .sort((a, b) => rank(a) - rank(b) || a.item_id.localeCompare(b.item_id))[0];
}

/** Identify the actual powered destination, including a replacement board on the same machine. */
export function powered_target(item: Item | null): { machine_id: string; board_id: string } | null {
    if (item === null || !item.state.powered || typeof item.kind === 'string' || !('machine' in item.kind)) return null;
    const board_id = item.kind.machine.board_ids[0];
    return board_id === undefined ? null : { machine_id: item.item_id, board_id };
}

/** One drawn cable: a wired pendant and the machine it is linked to. */
export interface CableLink { pendant_id: string; machine_id: string }

/** The wired-pendant cables to draw, one per pendant that resolves to a machine. */
export function cables(workshop: Workshop, is_wired: (item: Item) => boolean): CableLink[] {
    const result: CableLink[] = [];
    for (const item of Object.values(workshop.items)) {
        if (item === undefined || item.kind !== 'pendant' || item.location === 'trash' || !is_wired(item)) continue;
        const machine = resolve_link(workshop, item);
        if (machine !== null) result.push({ pendant_id: item.item_id, machine_id: machine.item_id });
    }
    return result;
}

/** Wheel clicks to a jog: each click is one step in the selected direction (a handwheel has no end stop). */
export function wheel_to_distance(clicks: number, step_mm: number): number {
    return Math.round(clicks * step_mm * 1000) / 1000;
}
