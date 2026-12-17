// Ours
import type { Item } from '@shared-types/generated';

/** What a click on a thing would do, in the player's words. */
export function item_hint(item: Item | undefined, is_core: boolean, is_switch = false): string | null {
    if (item === undefined) return null;
    if (is_switch) return `Switch ${item.name} ${item.state.powered ? 'off' : 'on'}`;
    if (item.kind === 'parcel') return `${item.name}: open it`;
    if (item.kind === 'computer') return is_core ? 'Use the computer' : `${item.name}: open or shut`;
    if (item.catalogue_id === 'name_plate') return `${item.name}: double click to rewrite it`;
    if (item.kind === 'pendant') return 'Pick up the pendant';
    if (typeof item.kind !== 'string' && 'machine' in item.kind) return is_core ? `${item.name}: step up to it` : item.name;
    return item.name;
}
