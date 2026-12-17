// Ours
import type { Workshop } from '@shared-types/generated';

export interface Destination { id: string; bench: number; x: number; label: string }

/** Only real, unboxed machines currently drawn on a bench can be visited. */
export function destinations(shop: Workshop, drawn: (id: string) => boolean): Destination[] {
    const choices: Destination[] = [];
    for (const item of Object.values(shop.items)) {
        if (!item || typeof item.kind === 'string' || typeof item.location === 'string' || !('surface' in item.location) || !drawn(item.item_id)) continue;
        const { slot, x_mm } = item.location.surface;
        const bench = shop.slots.findIndex(place => place.slot_id === slot);
        if (bench < 0) continue;
        choices.push({ id: item.item_id, bench, x: x_mm, label: item.name + ' · ' + (shop.slots[bench]?.label || 'Bench ' + (bench + 1)) });
    }
    return choices.sort((a, b) => a.bench - b.bench || a.x - b.x || a.id.localeCompare(b.id));
}
