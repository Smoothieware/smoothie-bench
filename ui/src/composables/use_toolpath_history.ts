// External
import { onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import type { ToolPathPoint } from '@shared-types/generated';
import { use_services } from '../services';

/** Fetches the full retained trail on demand for the selected session. */
export function use_toolpath_history(session_id: () => string | null) {
    const { api } = use_services();
    const points = shallowRef<readonly ToolPathPoint[] | null>(null);
    const is_loading = ref(false);
    const error = ref('');
    let pending: AbortController | null = null;

    /** Cancels the active request and switches to the live trail. */
    function close(): void {
        pending?.abort();
        pending = null;
        is_loading.value = false;
        points.value = null;
        error.value = '';
    }

    /** Captures the full retained range as it currently stands. */
    async function load(): Promise<void> {
        const id = session_id();
        if (id === null || pending !== null) return;
        const controller = new AbortController();
        pending = controller;
        is_loading.value = true;
        error.value = '';
        try {
            const result = await api.get_path({ session_id: id, signal: controller.signal });
            if (pending !== controller) return;
            if (result.is_ok) points.value = result.value.points;
            else error.value = result.error.message;
        } finally {
            if (pending === controller) {
                pending = null;
                is_loading.value = false;
            }
        }
    }

    watch(session_id, close);
    onBeforeUnmount(close);
    return { points, is_loading, error, close, load };
}
