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
    const moving = ref<{ item_id: string; from: Location } | null>(null);
    let queue: Promise<unknown> = Promise.resolve();

    function begin(item_id: string): void {
        const from = host.where(item_id);
        if (from !== null && can_nudge(from)) moving.value = { item_id, from };
    }

    /** Handles a key while moving; true when the room must ignore it. */
    function handle(event: KeyboardEvent): boolean {
        const active = moving.value;
        if (active === null) return false;
        event.preventDefault();
        if (event.key === 'Enter' || event.key.toLowerCase() === 'm') moving.value = null;
        else if (event.key === 'Escape') {
            moving.value = null;
            queue = queue.then(() => host.move(active.item_id, active.from));
        } else if (event.key === 'PageUp' || event.key === 'PageDown') {
            queue = queue.then(() => host.shift(active.item_id, event.key === 'PageUp'));
        } else {
            // Presses are applied one after another so that a fast key repeat starts from the confirmed place.
            queue = queue.then(() => {
                const at = host.where(active.item_id);
                const to = at === null ? null : nudged(at, event.key, event.shiftKey);
                return to === null ? undefined : host.move(active.item_id, to);
            });
        }
        return true;
    }

    return { moving, begin, handle };
}
