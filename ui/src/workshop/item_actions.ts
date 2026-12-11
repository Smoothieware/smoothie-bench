// Ours
import type { Item, ShopEntry, WorkshopCommand } from '@shared-types/generated';
import { can_nudge } from './keyboard_move';

/** Everything the item menu and the hover controls can ask for. */
export type ItemAction = 'open' | 'move' | 'rotate' | 'left' | 'info' | 'rename' | 'put_away' | 'pin' | 'duplicate' | 'trash' | 'more';

/** Which actions make sense for an item where it is now. */
export type ItemAbilities = { can_move: boolean; can_turn: boolean; can_put_away: boolean; can_pin: boolean; is_pinned: boolean; can_duplicate: boolean };

/** The turn about the vertical an item has where it lies. */
export function yaw_of(item: Item | null | undefined): number {
    const location = item?.location;
    if (location === undefined || location === 'trash') return 0;
    return 'surface' in location ? location.surface.yaw_deg : 'drawer' in location ? location.drawer.yaw_deg : 0;
}

/** Which actions the item offers where it is now. */
export function abilities_of(item: Item, catalogue: readonly ShopEntry[]): ItemAbilities {
    const location = item.location;
    const is_loose = location !== 'trash' && ('surface' in location || 'wall' in location || 'drawer' in location);
    return {
        can_move: can_nudge(location),
        can_turn: location !== 'trash' && ('surface' in location || 'drawer' in location),
        can_put_away: is_loose && !item.state.powered,
        can_pin: is_loose,
        is_pinned: item.state.home !== null && item.state.home !== undefined,
        can_duplicate: catalogue.some(entry => entry.id === item.catalogue_id && entry.for_sale),
    };
}

/** The single workshop command an action stands for, or null when it is handled on screen. */
export function command_of(action: ItemAction, item: Item): WorkshopCommand | null {
    const item_id = item.item_id;
    if (action === 'rotate' || action === 'left') return { rotate_item: { item_id, yaw_deg: yaw_of(item) + (action === 'rotate' ? 15 : -15) } };
    if (action === 'put_away') return { put_away: { item_id } };
    if (action === 'pin') return { pin_home: { item_id, is_pinned: item.state.home === null || item.state.home === undefined } };
    if (action === 'duplicate') return { place_order: { lines: [{ catalogue_id: item.catalogue_id, quantity: 1 }], slot_id: null } };
    return null;
}
