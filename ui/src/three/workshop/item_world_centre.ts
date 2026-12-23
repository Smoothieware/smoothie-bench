// External
import type * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { base_mm } from '../../workshop/pile';
import { item_centre, on_machine_centre } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';

/** What the room knows, to place an item. */
export interface CentreContext {
    meshes: ReadonlyMap<string, THREE.Object3D>;
    frames: readonly BenchFrame[];
    items: Record<string, Item | undefined>;
    entry_of: (item_id: string) => ShopEntry | undefined;
    catalogue: (catalogue_id: string) => ShopEntry | undefined;
}

/** World centre of an item: on a bench, wall or drawer from the layout, on a machine from the machine's own group. */
export function item_world_centre(context: CentreContext, item: Item, entry: ShopEntry): { x: number; y: number; z: number } | null {
    if (typeof item.location !== 'string' && 'on_machine' in item.location) {
        // The moving head already draws the vacuum nozzle.
        const vacuum = entry.tags?.includes('pick and place') && entry.tags.includes('nozzle');
        if (item.location.on_machine.mount === 'tool_mount' && vacuum) return null;
        const host = context.meshes.get(item.location.on_machine.machine);
        const host_entry = context.entry_of(item.location.on_machine.machine);
        if (host === undefined || host_entry === undefined) return null;
        return on_machine_centre({ x: host.position.x, y: host.position.y, z: host.position.z }, host_entry.size_mm, item.location.on_machine.mount, entry.size_mm);
    }
    const centre = item_centre(context.frames, item.location, entry.size_mm);
    // What lies on something else stands that much higher.
    if (centre !== null) centre.y += base_mm(context.items, context.catalogue, item.item_id) / 1000;
    return centre;
}
