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
 * along the row (ties go to the left) among the machines that are switched on, or among all when none is. Null when there is no machine.
 */
export function resolve_link(workshop: Workshop, device: Item): Item | null {
    const all = machines(workshop);
    if (all.length === 0) return null;
    const link = workshop.links.find(candidate => candidate.device === device.item_id);
    if (link !== undefined && link.mode === 'pinned' && link.target !== null) {
        const pinned = all.find(machine => machine.item_id === link.target);
        if (pinned !== undefined) return pinned;
    }
    const powered = all.filter(machine => machine.state.powered);
    const candidates = powered.length > 0 ? powered : all;
    const here = slot_index(workshop, device);
    if (here === null) return candidates[0] ?? null;
    let best: Item | null = null;
    let best_distance = Infinity;
    for (const machine of candidates) {
        const distance = Math.abs((slot_index(workshop, machine) ?? 99) - here);
        if (distance < best_distance) { best = machine; best_distance = distance; }
    }
    return best;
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
