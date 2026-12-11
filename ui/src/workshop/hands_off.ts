// Ours
import type { Item, Location, WorkshopCommand } from '@shared-types/generated';

/** Commands in which a hand reaches for one item. */
const HAND_COMMANDS = ['move_item', 'take_off', 'delete_item', 'set_hold', 'set_tight', 'nudge_on_table', 'put_away', 'shift_area'] as const;

const host_of = (location: Location | undefined): string | null =>
    location !== undefined && typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;

/** The machines whose work area, holder or spool a batch of commands reaches into. */
export function reached_machines(commands: readonly WorkshopCommand[], items: Readonly<Record<string, Item | undefined>>): string[] {
    const found = new Set<string>();
    for (const command of commands) {
        for (const name of HAND_COMMANDS) {
            const body = (command as unknown as Record<string, { item_id: string; to?: Location } | undefined>)[name];
            if (body === undefined) continue;
            for (const host of [host_of(items[body.item_id]?.location), host_of(body.to)]) if (host !== null) found.add(host);
        }
    }
    return [...found];
}

/** Why a hand action is refused. */
export function hands_off_message(machine_name: string): string {
    return `WKS_SPINDLE_RUNNING: the spindle of ${machine_name} is turning, or its state cannot be read. Stop it (M5 or Abort) before reaching into the machine.`;
}

/** The warning for a spindle start (M3 or M4) sent while the cutter is loose in its collet, else null. */
export function loose_start_warning(line: string, loose_tool_name: string | null): string | null {
    if (loose_tool_name === null || !/^\s*(?:N\d+\s*)?M0*[34](?!\d)/i.test(line)) return null;
    return `WKS_TOOL_LOOSE: the spindle was started with ${loose_tool_name} loose in the collet. Stop it and tighten the nut.`;
}
