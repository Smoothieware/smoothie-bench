// External
import { defineStore } from 'pinia';
import { ref, shallowRef } from 'vue';

// Ours
import type { RecordingDetails, RecordingStatus, RecordingSummary, SessionView } from '@shared-types/generated';
import { upload_name } from '../format/recording_row';
import { use_services } from '../services';

/** How often the live session's recording is read. */
export const RECORDING_PERIOD_MS = 2000;

/** The recordings library and the live session's recording. */
export const use_recordings_store = defineStore('recordings', () => {
    const services = use_services();
    const recordings = shallowRef<readonly RecordingSummary[]>([]);
    const details = shallowRef<RecordingDetails | null>(null);
    const session = shallowRef<SessionView | null>(null);
    const active = shallowRef<RecordingStatus | null>(null);
    const error = ref<string | null>(null);
    const is_loaded = ref(false);
    const is_busy = ref(false);
    let is_polling = false;

    /** Reads the library. */
    async function load(): Promise<void> {
        const result = await services.recordings.list();
        if (result.is_ok) {
            recordings.value = result.value.items;
            is_loaded.value = true;
        } else error.value = result.error.message;
    }

    /** Reads the live session and whether it records; a finished recording refreshes the library. */
    async function poll(): Promise<void> {
        if (is_polling) return;
        is_polling = true;
        const listed = await services.api.list_sessions();
        if (listed.is_ok) session.value = listed.value.items.find(item => item.kind === 'live') ?? null;
        const before = active.value;
        if (session.value === null) active.value = null;
        else {
            const status = await services.recordings.session_status(session.value.id);
            if (status.is_ok) active.value = status.value.status;
        }
        if (before !== null && active.value === null) await load();
        is_polling = false;
    }

    /** Reads now and every period; call the result to stop. */
    function follow(): () => void {
        void load();
        void poll();
        const timer = setInterval(() => void poll(), RECORDING_PERIOD_MS);
        return () => clearInterval(timer);
    }

    /** Runs one change, shows its refusal and reads the library again. */
    async function change(run: () => Promise<{ is_ok: boolean; error?: { message: string } }>): Promise<boolean> {
        if (is_busy.value) return false;
        is_busy.value = true;
        error.value = null;
        const result = await run();
        if (!result.is_ok) error.value = result.error?.message ?? 'the request failed';
        await load();
        is_busy.value = false;
        return result.is_ok;
    }

    /** Starts or stops the live session's recording. */
    async function set_recording(action: 'start' | 'stop', name: string): Promise<void> {
        const id = session.value?.id;
        if (id === undefined) return;
        await change(() => services.recordings.control(id, { action, name: name.trim() === '' ? null : name.trim() }));
        await poll();
    }

    /** Shows one recording. */
    async function select(id: string): Promise<void> {
        const result = await services.recordings.details(id);
        details.value = result.is_ok ? result.value : null;
        if (!result.is_ok) error.value = result.error.message;
    }

    /** Renames; the details follow. */
    async function rename(id: string, name: string): Promise<boolean> {
        const done = await change(() => services.recordings.rename(id, name));
        if (done && details.value?.summary.id === id) await select(name);
        return done;
    }

    /** Deletes; its details are closed. */
    async function remove(id: string): Promise<void> {
        const done = await change(() => services.recordings.remove(id));
        if (done && details.value?.summary.id === id) details.value = null;
    }

    /** Adds a file to the library under its own name. */
    async function upload(file: File): Promise<void> {
        await change(() => services.recordings.upload(upload_name(file.name), file));
    }

    return { recordings, details, session, active, error, is_loaded, is_busy, load, poll, follow, set_recording, select, rename, remove, upload };
});
