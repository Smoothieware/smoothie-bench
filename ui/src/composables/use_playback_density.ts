import { onBeforeUnmount, shallowRef, watch } from 'vue';
import type { PlaybackDensity } from '@shared-types/generated';
import { use_services } from '../services';

/** Refreshes the timeline every five simulated seconds and when the selected session changes. */
export function use_playback_density(session_id: () => string | null, time_us: () => number, flow: () => string) {
    const { api } = use_services();
    const density = shallowRef<PlaybackDensity | null>(null);
    const error = shallowRef<string | null>(null);
    let request: AbortController | null = null;
    let pending = false;

    async function refresh(id: string): Promise<void> {
        if (request !== null) {
            pending = true;
            return;
        }
        const next = new AbortController();
        request = next;
        try {
            const result = await api.get_playback_density(id, next.signal);
            if (request !== next) return;
            if (result.is_ok) {
                density.value = result.value;
                error.value = null;
            } else {
                error.value = result.error.message;
            }
        } finally {
            if (request === next) {
                request = null;
                if (pending) {
                    pending = false;
                    void refresh(id);
                }
            }
        }
    }

    watch([session_id, () => Math.ceil(time_us() / 5_000_000), flow], ([id], [previous]) => {
        if (id !== previous) {
            request?.abort();
            request = null;
            pending = false;
            density.value = null;
            error.value = null;
        }
        if (id !== null) void refresh(id);
    });
    onBeforeUnmount(() => {
        request?.abort();
        request = null;
        pending = false;
    });
    return { density, error };
}
