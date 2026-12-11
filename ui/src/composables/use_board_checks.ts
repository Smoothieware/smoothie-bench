// External
import { onBeforeUnmount, watch } from 'vue';

// Ours
import { use_services } from '../services';
import { use_compatibility_store } from '../stores/compatibility';
import { use_definition_editor_store } from '../stores/definition_editor';

/** Keeps the board check current while the builder is open, and offers a missing module once. */
export function use_board_checks(machine_id: () => string | null): void {
    const services = use_services();
    const editor = use_definition_editor_store();
    const store = use_compatibility_store();

    /** Checks again, then offers what is missing. */
    async function check(): Promise<void> {
        await store.refresh(machine_id());
        await store.offer_module();
    }

    // Side effect only: another machine, or a newly saved one, needs a new check from the server.
    watch([machine_id, () => editor.revision], () => void check(), { immediate: true });
    // Board events only arrive over an open socket (a no-op when it is already connected).
    services.ws.connect();
    const unsubscribe = services.ws.subscribe({ kind: 'boards' }, {
        on_board_files: () => void check(),
        on_compatibility: changed => {
            if (changed === machine_id()) void check();
        },
    });
    onBeforeUnmount(unsubscribe);
}
