// External
import { computed, type Ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import type { use_workshop_store } from '../stores/workshop';
import type { Services } from '../services';
import { powered_boards, stop_all } from './stop_all';

/** What the emergency stop needs; passed explicitly. */
export interface EmergencyStopDeps {
    store: ReturnType<typeof use_workshop_store>;
    services: Services;
    halt_note: Ref<string | null>;
    is_machine: (item: Item) => boolean;
    play_alarm: () => void;
    /** Runs first and synchronously: edits in progress (the feed dial) are invalidated before any command is sent. */
    before_stop?: (only: string | null) => void;
}

/**
 * The emergency stop. It never waits behind another command: it asks the board directory and sends the stop path
 * immediately; the ordinary panel operations keep their own one-in-flight policy elsewhere.
 */
export function use_emergency_stop(deps: EmergencyStopDeps) {
    const powered_count = computed(() => deps.store.items.filter(item => item.state.powered && deps.is_machine(item)).length);

    /** Stops every powered machine, or only the one given by item id. */
    async function halt_all(only?: unknown): Promise<void> {
        deps.play_alarm();
        deps.before_stop?.(typeof only === 'string' ? only : null);
        const boards = await deps.services.boards.list();
        const items = typeof only === 'string' ? deps.store.items.filter(item => item.item_id === only) : deps.store.items;
        deps.halt_note.value = boards.is_ok
            ? await stop_all(deps.services.board_control, powered_boards(items, boards.value.items))
            : boards.error.message;
    }

    return { powered_count, halt_all };
}
