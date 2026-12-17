// External
import { ref, type Ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import type { use_workshop_store } from '../stores/workshop';

/** What the power switch needs from the page; passed explicitly so the switch owns no hidden state. */
export interface PowerSwitchDeps {
    store: ReturnType<typeof use_workshop_store>;
    refresh_boards: () => Promise<void>;
    work_note: Ref<string | null>;
    sync_scene: () => void;
    play_click: () => void;
    /** Lights the rocker's bezel while the switch waits for the board. */
    set_pending?: (item_id: string, is_pending: boolean) => void;
}

/**
 * Switching a machine on or off. One switch at a time: a second press while the first is still in flight would repeat it
 * and be refused, so it is ignored. The switch's authoritative position is the item's confirmed `powered` flag.
 */
export function use_power_switch(deps: PowerSwitchDeps) {
    const is_switching = ref(false);

    async function switch_power(item: Item): Promise<void> {
        deps.work_note.value = null;
        await deps.store.set_power(item.item_id, !item.state.powered);
        await deps.refresh_boards();
        if (deps.store.contents_notes.length > 0) deps.work_note.value = deps.store.contents_notes.join(' ');
    }

    async function toggle_power(item: Item): Promise<void> {
        if (is_switching.value) return;
        is_switching.value = true;
        deps.set_pending?.(item.item_id, true);
        try { await switch_power(item); } finally { is_switching.value = false; deps.set_pending?.(item.item_id, false); }
    }

    /** A press on the physical rocker. */
    function flip_power(item_id: string): void {
        const item = deps.store.workshop?.items[item_id];
        if (item === undefined) return;
        deps.play_click();
        void toggle_power(item).then(deps.sync_scene);
    }

    return { is_switching, toggle_power, flip_power };
}
