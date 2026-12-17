// Ours
import type { Item, Workshop } from '@shared-types/generated';
import type { use_workshop_store } from '../stores/workshop';
import { slot_index } from './links';

/** Name of the bench a machine stands on; a row may hold several machines of one model. */
export function bench_label(workshop: Workshop | null, item: Item): string {
    const index = workshop === null ? null : slot_index(workshop, item);
    return index === null ? item.item_id : workshop?.slots[index]?.label || `Bench ${index + 1}`;
}

/** Links a laptop or pendant to a machine, or to the nearest one for null. Answers the problem in words, empty when done. */
export async function link_device(store: ReturnType<typeof use_workshop_store>, device: string, target: string | null): Promise<string> {
    try {
        const result = await store.send([{ link_device: { device, mode: target === null ? 'nearest' : 'pinned', target } }]);
        return result.is_ok ? '' : store.problem?.message ?? 'Could not change the link.';
    } catch (error) {
        return error instanceof Error ? error.message : 'Could not change the link.';
    }
}
