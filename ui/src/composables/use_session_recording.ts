// External
import { onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import type { SessionRecording } from '@shared-types/generated';
import { use_services } from '../services';
import { RECORDING_PERIOD_MS } from '../stores/recordings';

/** Follows and controls recording for the selected live session. */
export function use_session_recording(session_id: () => string | null) {
    const { recordings } = use_services();
    const recording = shallowRef<SessionRecording | null>(null);
    const pending = ref(false);
    const error = ref<string | null>(null);
    let latest: AbortController | null = null;
    let disposed = false;

    /** Read server status only when no other read is in flight. */
    async function refresh(): Promise<void> {
        const id = session_id();
        if (disposed || id === null || latest !== null || pending.value) return;
        const controller = new AbortController();
        latest = controller;
        try {
            const result = await recordings.session_status(id, controller.signal);
            if (controller.signal.aborted) return;
            if (result.is_ok) recording.value = result.value;
            else error.value = result.error.message;
        } finally {
            if (latest === controller) latest = null;
        }
    }

    /** Toggle recording and confirm status from the server. */
    async function toggle(): Promise<void> {
        const id = session_id();
        if (id === null || recording.value === null || pending.value) return;
        pending.value = true;
        error.value = null;
        latest?.abort();
        latest = null;
        try {
            const action = recording.value.is_active ? 'stop' : 'start';
            const result = await recordings.control(id, { action, name: null });
            if (!disposed && session_id() === id && !result.is_ok) error.value = result.error.message;
        } finally {
            pending.value = false;
        }
        await refresh();
    }

    /** Puts a named marker into the running recording. */
    async function mark(label: string): Promise<boolean> {
        const id = session_id();
        if (id === null || !recording.value?.is_active || label.trim() === '') return false;
        error.value = null;
        const result = await recordings.control(id, { action: 'marker', name: null, label: label.trim() });
        if (!result.is_ok) error.value = result.error.message;
        return result.is_ok;
    }

    watch(session_id, () => {
        latest?.abort();
        latest = null;
        recording.value = null;
        error.value = null;
        void refresh();
    }, { immediate: true });
    const timer = setInterval(() => void refresh(), RECORDING_PERIOD_MS);
    onBeforeUnmount(() => {
        disposed = true;
        clearInterval(timer);
        latest?.abort();
    });
    return { recording, pending, error, toggle, mark };
}
