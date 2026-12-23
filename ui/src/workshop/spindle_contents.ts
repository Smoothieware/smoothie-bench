// External
import { reactive } from 'vue';

// Ours
import type { Item, ShopEntry, ToolAssemblyView } from '@shared-types/generated';

/** The tool each running machine's simulator reports as loaded, by machine item id. */
interface Contents {
    tool: string | null;
    slot: number | null;
    assemblies: readonly ToolAssemblyView[];
    revision: string;
}

const active = reactive(new Map<string, Contents>());

/** Look up the actual owner even when no assembly is loaded. */
export function assembly_of(machine_id: string, item_id: string): ToolAssemblyView | undefined {
    return active.get(machine_id)?.assemblies.find(one => one.workshop_item_id === item_id);
}

/** A selection can change between identical cutters without any joint moving. */
export function note_active_tool(machine_id: string, tool_id: string | null, slot: number | null = null, assemblies: readonly ToolAssemblyView[] = []): boolean {
    if (tool_id === null && !assemblies.length) return active.delete(machine_id);
    const revision = JSON.stringify(assemblies);
    const previous = active.get(machine_id);
    if (previous?.tool === tool_id && previous.slot === slot && previous.revision === revision) return false;
    active.set(machine_id, { tool: tool_id, slot, assemblies, revision });
    return true;
}

export function active_tool_of(machine_id: string): string | null { return active.get(machine_id)?.tool ?? null; }

/**
 * The item in a machine's spindle. A tool changer takes a tool without the workshop moving it (it stays the rack
 * slot's item, so it has a home to return to), so with an empty tool mount the rack item whose simulator tool is
 * loaded counts.
 */
export function spindle_item(items: readonly Item[], entry_of: (catalogue_id: string) => ShopEntry | undefined, machine_id: string): Item | null {
    const loaded = active.get(machine_id);
    const owner = loaded?.assemblies.find(one => one.owner === 'spindle');
    if (owner?.workshop_item_id) {
        const held = items.find(item => item.item_id === owner.workshop_item_id);
        if (!held || typeof held.location === 'string' || !('on_machine' in held.location)) return null;
        return held.location.on_machine.machine === machine_id ? held : null;
    }
    let from_rack: Item | null = null;
    for (const item of items) {
        if (typeof item.location === 'string' || !('on_machine' in item.location) || item.location.on_machine.machine !== machine_id) continue;
        const where = item.location.on_machine.mount;
        if (where === 'tool_mount') return item;
        if (!loaded?.tool || assembly_of(machine_id, item.item_id) || typeof where !== 'object' || !('changer_slot' in where)) continue;
        if (entry_of(item.catalogue_id)?.sim_tool !== loaded.tool) continue;
        if (loaded.slot !== null && where.changer_slot.n !== loaded.slot) continue;
        if (from_rack !== null) return null;
        from_rack = item;
    }
    return from_rack;
}
