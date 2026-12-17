// External
import { ref } from 'vue';

// Ours
import type { Location } from '@shared-types/generated';
import { can_nudge, nudged } from './keyboard_move';

/** What keyboard move mode needs from the room. */
export interface MoveHost {
    /** Where an item is now. */
    where: (item_id: string) => Location | null;
    /** Asks the server to move it; the server may refuse and says why. */
    move: (item_id: string, to: Location) => Promise<unknown>;
    /** Asks the server to carry it one area up (towards the wall) or down (towards the drawers). */
    shift: (item_id: string, is_up: boolean) => Promise<unknown>;
}

/** Keyboard move mode: arrows move the item, Enter keeps the new place, Escape puts it back. */
export function use_keyboard_move(host: MoveHost) {
    const moving = ref<{ item_id: string; from: Location; expected: string } | null>(null);
    let queue: Promise<unknown> = Promise.resolve();

    function begin(item_id: string): void {
        const from = host.where(item_id);
        if (from !== null && can_nudge(from)) moving.value = { item_id, from, expected: JSON.stringify(from) };
    }

    /** Puts the item back where it was and ends the move. True only when a move was in progress. */
    function cancel(): boolean {
        const active = moving.value;
        if (active === null) return false;
        moving.value = null;
        queue = queue.then(() => {
            const at = JSON.stringify(host.where(active.item_id));
            if (at === active.expected && at !== JSON.stringify(active.from)) return host.move(active.item_id, active.from);
            return undefined;
        });
        return true;
    }

    /** Handles a key while moving; true when the room must ignore it. */
    function handle(event: KeyboardEvent): boolean {
        const active = moving.value;
        if (active === null) return false;
        event.preventDefault();
        if (event.key === 'Enter' || event.key.toLowerCase() === 'm') moving.value = null;
        else if (event.key === 'Escape') cancel();
        else {
            // A remote move owns its new location. Never overwrite it on repeat or Escape.
            queue = queue.then(async () => {
                const at = host.where(active.item_id);
                if (!at || JSON.stringify(at) !== active.expected) {
                    if (moving.value === active) moving.value = null;
                    return;
                }
                if (event.key === 'PageUp' || event.key === 'PageDown') await host.shift(active.item_id, event.key === 'PageUp');
                else {
                    const to = nudged(at, event.key, event.shiftKey);
                    if (!to || JSON.stringify(to) === active.expected) return;
                    await host.move(active.item_id, to);
                }
                active.expected = JSON.stringify(host.where(active.item_id));
            });
        }
        return true;
    }

    return { moving, begin, handle, cancel };
}
