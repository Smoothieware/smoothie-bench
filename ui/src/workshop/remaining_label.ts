// Ours
import type { ShopEntry } from '@shared-types/generated';

/** What is left of a consumable: filament is measured in millimetres, glue and tape in applications. */
export function remaining_label(entry: ShopEntry | undefined, remaining: number): string {
    const is_adhesive = entry?.tags.some(tag => tag === 'glue' || tag === 'tape') === true;
    return is_adhesive ? `Applications left: ${Math.floor(remaining)}` : `Filament left: ${(remaining / 1000).toFixed(2)} m`;
}
