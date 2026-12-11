// External
import { onBeforeUnmount, onMounted, shallowRef } from 'vue';
import type { ShallowRef } from 'vue';
import type { BoardSessionView, BoardView } from '@shared-types/generated';

// Ours
import { use_services } from '../services';

/** What a board has streamed to its simulator, read every two seconds while the caller is shown. */
export function use_board_stream(board: () => BoardView | null): ShallowRef<BoardSessionView | null> {
    const services = use_services();
    const view = shallowRef<BoardSessionView | null>(null);
    let timer: ReturnType<typeof setInterval> | undefined;

    /** Reads the session's latest state. */
    async function read(): Promise<void> {
        const current = board();
        if (!current?.session_id) {
            view.value = null;
            return;
        }
        const result = await services.api.get_state(current.session_id);
        if (result.is_ok) view.value = result.value.session.boards.find(item => item.board_id === current.definition.board_id) ?? null;
    }

    onMounted(() => {
        void read();
        timer = setInterval(() => void read(), 2000);
    });
    onBeforeUnmount(() => clearInterval(timer));
    return view;
}
