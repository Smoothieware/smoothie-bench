// External
import { computed, onBeforeUnmount, ref, watch } from 'vue';

// Ours
import type { BoardView, Item } from '@shared-types/generated';
import { use_workshop_store } from '../stores/workshop';
import { powered_target } from './links';

interface DeviceLink {
    device: () => string | null | undefined;
    target: () => Item | null;
    session?: () => string;
    directory?: () => ReadonlyMap<string, BoardView>;
}

/** A late board lookup must never reconnect a device to a previous target. */
export function use_device_board(options: DeviceLink) {
    const store = use_workshop_store();
    const destination = computed(() => powered_target(options.target()));
    const standalone = ref<BoardView | null>(null);
    const board = computed(() => {
        const id = destination.value?.board_id;
        if (!id) return null;
        const found = options.directory ? options.directory().get(id) : standalone.value;
        if (options.session && found?.session_id !== options.session()) return null;
        return found?.definition.board_id === id && found.status.state === 'running' ? found : null;
    });
    // Restart the whole panel on a session replacement, so a held input can only finish on its original socket.
    const key = computed(() => JSON.stringify([options.device(), destination.value, board.value?.session_id, board.value?.status.started_at, board.value?.urls]));

    // The developer machine view can mount a pendant outside the room, without a shared directory.
    if (!options.directory) {
        let version = 0;
        let timer: ReturnType<typeof setTimeout> | null = null;
        const clear = (): void => {
            version++;
            if (timer !== null) clearTimeout(timer);
            standalone.value = null;
        };
        const refresh = async (id: string, owner: number): Promise<void> => {
            await store.settled();
            if (version !== owner) return;
            const found = await store.find_board(id);
            if (version !== owner) return;
            standalone.value = found;
            timer = setTimeout(() => { void refresh(id, owner); }, found?.session_id ? 5000 : 2000);
        };
        watch(() => destination.value?.board_id, id => {
            clear();
            if (id) void refresh(id, version);
        }, { immediate: true, flush: 'sync' });
        onBeforeUnmount(clear);
    }
    return { key, board };
}
