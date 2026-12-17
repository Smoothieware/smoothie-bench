// External
import { onBeforeUnmount, onMounted, shallowRef } from 'vue';
import type { ShallowRef } from 'vue';
import type { BoardView } from '@shared-types/generated';

// Ours
import { use_services } from '../services';

/** Whether a running board's firmware answers on the network, asked every two seconds while the caller is shown. */
export function use_board_network(board: () => BoardView | null): ShallowRef<boolean> {
    const services = use_services();
    const is_ready = shallowRef(false);
    let timer: ReturnType<typeof setInterval> | undefined;
    // A slow answer must not stack a second request behind it.
    let is_reading = false;

    /** Asks the server to try the board's HTTP port. */
    async function read(): Promise<void> {
        const current = board();
        if (current?.status.state !== 'running') {
            is_ready.value = false;
            return;
        }
        if (is_reading) return;
        is_reading = true;
        try {
            const result = await services.boards?.network(current.definition.board_id);
            if (result?.is_ok) is_ready.value = result.value.is_ready;
        } finally {
            is_reading = false;
        }
    }

    onMounted(() => {
        void read();
        timer = setInterval(() => void read(), 2000);
    });
    onBeforeUnmount(() => clearInterval(timer));
    return is_ready;
}
