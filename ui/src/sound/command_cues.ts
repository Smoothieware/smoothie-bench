// Ours
import type { Location, ShopEntry, Workshop, WorkshopCommand } from '@shared-types/generated';
import type { Cue } from './cues';

export interface PlacementContact {
    workshop: string;
    revision: number;
    command: string;
    item: string;
    cue: Cue;
    destination: Location;
    mass_g: number | null;
}

/** Match placement cues to the declared material when the catalogue supplies one. */
export function contact_cue(cue: Cue, entry: ShopEntry | undefined): Cue {
    if (cue !== 'drop' && cue !== 'drop_metal') return cue;
    if (entry?.kind === 'parcel') return 'parcel_contact';
    const material = entry?.material ?? '';
    if (/wood|oak|mdf|balsa|plywood/.test(material)) return 'wood_contact';
    if (cue === 'drop_metal' && (!material || /steel|iron|aluminium|brass|copper/.test(material))) return 'metal_contact';
    return cue;
}

/** The sound of putting an item somewhere. */
function move_cue(command: Extract<WorkshopCommand, { move_item: unknown }>['move_item'], before: Workshop | null): Cue {
    const to = command.to;
    if (to === 'trash') return 'trash';
    if ('on_machine' in to) return 'mount';
    if ('drawer' in to) return 'drawer_drop';
    if ('wall' in to) return 'hang';
    if ('floor' in to) return 'drop_floor';
    const kind = before?.items[command.item_id]?.kind;
    return kind === 'stock' || kind === 'tool' || kind === 'workholding' ? 'drop_metal' : 'drop';
}

/** The sound of one accepted command, or null when it is silent bookkeeping. */
function cue_of(command: WorkshopCommand, before: Workshop | null): Cue | null {
    if ('move_item' in command) return move_cue(command.move_item, before);
    if ('move_formation' in command) {
        const first = command.move_formation.roots[0];
        return first ? move_cue({ item_id: first[0], to: first[2] }, before) : null;
    }
    if ('set_power' in command) return command.set_power.on ? 'power_on' : 'power_off';
    if ('set_basket' in command) {
        const count = (lines: readonly { quantity: number }[]): number => lines.reduce((sum, line) => sum + line.quantity, 0);
        return count(command.set_basket.lines) >= count(before?.basket ?? []) ? 'basket' : 'unbasket';
    }
    if ('set_tight' in command) return command.set_tight.tight ? 'tighten' : 'loosen';
    // The battery drains by itself in steps; only a fresh one is heard.
    if ('set_battery' in command) return command.set_battery.level >= 1 ? 'battery' : null;
    const named: Partial<Record<string, Cue>> = {
        add_slot: 'bench_add', remove_slot: 'trash', move_slot: 'bench_move', rename_slot: 'rename', rename_item: 'rename',
        delete_item: 'trash', restore_item: 'restore', place_order: 'order', order_design: 'order', unpack_parcel: 'unpack',
        sort_into_storage: 'drawer_drop', arrange_drawer: 'drawer_drop', put_away: 'drawer_drop', rotate_item: 'rotate',
        link_device: 'cable', unlink_device: 'cable', edit_stand: 'tighten', take_off: 'take_off', add_print: 'drop',
        set_hold: 'clamp', fill_coolant: 'pour', pin_home: 'pin', shift_area: 'nudge', set_wishlist: 'wish',
        set_settings: 'toggle', set_table_placement: 'nudge',
    };
    return named[Object.keys(command)[0] ?? ''] ?? null;
}

/** A batch makes one sound: the first of its commands that has one (so an order does not also empty the basket aloud). */
export function cue_for_commands(commands: readonly WorkshopCommand[], before: Workshop | null): Cue | null {
    for (const command of commands) {
        const cue = cue_of(command, before);
        if (cue !== null) return cue;
    }
    return null;
}
