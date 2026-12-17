// Ours
import type { Item, Location, ShopEntry, WorkshopCommand } from '@shared-types/generated';
import { can_nudge } from './keyboard_move';

/** Everything the item menu and the hover controls can ask for. */
export type ItemAction = 'open' | 'move' | 'rotate' | 'left' | 'rotate_eighth' | 'left_eighth' | 'reset_turn' | 'info' | 'rename' | 'put_away' | 'pin' | 'duplicate' | 'trash' | 'more';

/** Degrees of one click on a turn button, and of a Shift+click (an eighth of a turn). */
export const TURN_STEP_DEG = 5;
export const TURN_EIGHTH_DEG = 45;

/** Which actions make sense for an item where it is now. */
export type ItemAbilities = { can_move: boolean; can_turn: boolean; can_put_away: boolean; can_pin: boolean; is_pinned: boolean; can_duplicate: boolean };

/** The turn about the vertical an item has where it lies. */
export function yaw_of(item: Item | null | undefined): number {
    const location = item?.location;
    if (location === undefined || location === 'trash') return 0;
    return 'surface' in location ? location.surface.yaw_deg : 'drawer' in location ? location.drawer.yaw_deg : 0;
}

/** Whether an item can be turned where it lies: on a bench top or in a drawer. */
export function can_turn_at(location: Location): boolean {
    return location !== 'trash' && ('surface' in location || 'drawer' in location);
}

/** Which actions the item offers where it is now. */
export function abilities_of(item: Item, catalogue: readonly ShopEntry[]): ItemAbilities {
    const location = item.location;
    const is_loose = location !== 'trash' && ('surface' in location || 'wall' in location || 'drawer' in location);
    return {
        can_move: can_nudge(location),
        can_turn: can_turn_at(location),
        can_put_away: is_loose && !item.state.powered,
        can_pin: is_loose,
        is_pinned: item.state.home !== null && item.state.home !== undefined,
        can_duplicate: catalogue.some(entry => entry.id === item.catalogue_id && entry.for_sale),
    };
}

/** The single workshop command an action stands for, or null when it is handled on screen. */
export function command_of(action: ItemAction, item: Item): WorkshopCommand | null {
    const item_id = item.item_id;
    if (action === 'rotate' || action === 'left') return { rotate_item: { item_id, yaw_deg: yaw_of(item) + (action === 'rotate' ? TURN_STEP_DEG : -TURN_STEP_DEG) } };
    if (action === 'rotate_eighth' || action === 'left_eighth') return { rotate_item: { item_id, yaw_deg: yaw_of(item) + (action === 'rotate_eighth' ? TURN_EIGHTH_DEG : -TURN_EIGHTH_DEG) } };
    if (action === 'reset_turn') return { rotate_item: { item_id, yaw_deg: 0 } };
    if (action === 'put_away') return { put_away: { item_id } };
    if (action === 'pin') return { pin_home: { item_id, is_pinned: item.state.home === null || item.state.home === undefined } };
    if (action === 'duplicate') return { place_order: { lines: [{ catalogue_id: item.catalogue_id, quantity: 1 }], slot_id: null } };
    return null;
}

/** What the pointer or keyboard is over, as plain facts (no scene objects), so the same answer feeds hover, cursor, click and screen readers. */
export interface RoomActionFacts {
    item: Item | undefined;
    is_core: boolean;
    /** The switch, emergency stop, lid, screen or button part under the pointer, when there is one. */
    part: { kind: 'estop' | 'rocker' | 'lid' | 'screen' | 'button' | 'dial'; words: string } | null;
    is_stage: boolean;
    /** Why nothing may be done right now (a gesture is running, a prompt is open), or null. */
    blocked_reason: string | null;
}

/** The one description of what a click on a thing does. */
export interface RoomActionDescription {
    kind: 'none' | 'power' | 'estop' | 'lid' | 'screen' | 'button' | 'dial' | 'open_parcel' | 'use_computer' | 'toggle_computer' | 'rename_plate' | 'pick_up' | 'enter_machine' | 'select' | 'orbit';
    /** The short verb phrase shown as the hint. */
    phrase: string | null;
    cursor: 'default' | 'pointer' | 'grab' | 'not-allowed';
    is_enabled: boolean;
    blocked_reason: string | null;
    /** Stable between frames while the same thing is under the pointer; a click compares it again at release. */
    target_key: string;
    /** What a screen reader reads for the same thing. */
    accessible_name: string;
}

/** Describes what a click would do; the click handler calls it again at release, so a stale hover can never authorize a command. */
export function describe_room_action(facts: RoomActionFacts): RoomActionDescription {
    const { item, part, is_core, is_stage, blocked_reason } = facts;
    const id = item?.item_id ?? 'none';
    const make = (kind: RoomActionDescription['kind'], phrase: string | null, cursor: RoomActionDescription['cursor'], key: string): RoomActionDescription => {
        const is_enabled = blocked_reason === null && kind !== 'none';
        return { kind, phrase, cursor: blocked_reason !== null ? 'not-allowed' : cursor, is_enabled, blocked_reason, target_key: `${id}:${key}`, accessible_name: phrase ?? (item?.name ?? 'Empty space') };
    };
    if (part?.kind === 'lid') return make('lid', part.words, 'pointer', 'lid');
    if (part?.kind === 'estop') return make('estop', 'Emergency stop', 'pointer', 'estop');
    if (part?.kind === 'screen') return make('screen', 'Open the control screen', 'pointer', 'screen');
    if (part?.kind === 'dial') return make('dial', part.words, 'grab', 'dial');
    if (part?.kind === 'button') return make('button', part.words, 'pointer', `button:${part.words}`);
    if (item !== undefined && part?.kind === 'rocker') return make('power', `Switch ${item.name} ${item.state.powered ? 'off' : 'on'}`, 'pointer', 'power');
    if (is_stage) return make('orbit', 'Drag to orbit · wheel to zoom · double-click to centre', 'grab', 'stage');
    if (item === undefined) return make('none', null, 'default', 'none');
    if (item.kind === 'parcel') return make('open_parcel', `${item.name}: open it`, 'pointer', 'parcel');
    if (item.kind === 'computer') return is_core ? make('use_computer', 'Use the computer', 'pointer', 'core') : make('toggle_computer', `${item.name}: open or shut`, 'pointer', 'frame');
    if (item.catalogue_id === 'name_plate') return make('rename_plate', `${item.name}: double click to rewrite it`, 'pointer', 'plate');
    if (item.kind === 'pendant') return make('pick_up', 'Pick up the pendant', 'grab', 'pendant');
    if (typeof item.kind !== 'string' && 'machine' in item.kind) return is_core ? make('enter_machine', `${item.name}: step up to it`, 'pointer', 'core') : make('select', item.name, 'pointer', 'frame');
    return make('select', item.name, 'pointer', 'frame');
}
