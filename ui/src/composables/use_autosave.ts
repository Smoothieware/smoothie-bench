// External
import { onScopeDispose, readonly, ref } from 'vue';

/** The visible phase of a queued save. */
export type SavingState = 'idle' | 'pending' | 'saving' | 'saved' | 'error';

/** Toggles save immediately; typed values get time to settle. */
export type SaveKind = 'toggle' | 'text' | 'number' | 'large_editor';

const SAVE_DELAY_MS: Record<SaveKind, number> = { toggle: 0, text: 600, number: 600, large_editor: 1000 };

/** Coalesces unsent edits and serializes writes so an older value cannot reach storage last. */
export function use_autosave<T>(save: (value: T) => Promise<boolean>) {
    const saving_state = ref<SavingState>('idle');
    let queued: { value: T; is_ready: boolean } | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let saving: Promise<void> | null = null;

    /** Saves each ready edit in order, until the queue is empty or a newer edit is still settling. */
    async function drain(): Promise<void> {
        while (queued?.is_ready) {
            const { value } = queued;
            queued = null;
            saving_state.value = 'saving';
            try {
                saving_state.value = await save(value) ? 'saved' : 'error';
            } catch {
                saving_state.value = 'error';
            }
        }
        if (queued !== null) saving_state.value = 'pending';
        saving = null;
    }

    /** Makes the pending value ready and waits for it to be saved. */
    function flush(): Promise<void> {
        if (timer !== null) {
            clearTimeout(timer);
            timer = null;
        }
        if (queued !== null) {
            queued.is_ready = true;
            saving ??= Promise.resolve().then(drain);
        }
        return saving ?? Promise.resolve();
    }

    /** Replaces any unsent edit with the current value and resets the debounce. */
    function queue(value: T, kind: SaveKind): void {
        if (timer !== null) clearTimeout(timer);
        timer = null;
        queued = { value, is_ready: false };
        if (saving === null) saving_state.value = 'pending';
        const delay = SAVE_DELAY_MS[kind];
        if (delay === 0) void flush();
        else timer = setTimeout(() => { void flush(); }, delay);
    }

    /** Gives deferred preferences a final chance to reach browser storage when the page closes. */
    function before_unload(): void {
        void flush();
    }

    if (typeof window !== 'undefined') window.addEventListener('beforeunload', before_unload);
    onScopeDispose(() => {
        if (typeof window !== 'undefined') window.removeEventListener('beforeunload', before_unload);
        void flush();
    });

    return { saving_state: readonly(saving_state), queue, flush };
}
