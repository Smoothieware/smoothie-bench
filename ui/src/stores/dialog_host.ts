// External
import { defineStore } from 'pinia';
import { computed, onScopeDispose, shallowRef } from 'vue';

/** A decision shown in the shared dialog host. */
export interface ConfirmationRequest {
    title: string;
    message: string;
    confirm_label: string;
    is_destructive?: boolean;
    dedupe_key?: string;
}

interface ConfirmationDialog extends ConfirmationRequest {
    id: number;
}

/** Queues dialogs and resolves each async caller once, even when its component unmounts. */
export const use_dialog_host = defineStore('dialog_host', () => {
    const stack = shallowRef<ConfirmationDialog[]>([]);
    const active = computed(() => stack.value[0] ?? null);
    const pending = new Map<number, { answer: Promise<boolean>; finish: (value: boolean) => void }>();
    let next_id = 0;

    /** Resolves a request and displays the next queued dialog. */
    function resolve(id: number, confirmed: boolean): void {
        const request = pending.get(id);
        if (request === undefined) return;
        pending.delete(id);
        stack.value = stack.value.filter(dialog => dialog.id !== id);
        request.finish(confirmed);
    }

    /** Requests one confirmation, deduplicating repeated clicks from the same action. */
    function request_confirmation(request: ConfirmationRequest, signal?: AbortSignal): Promise<boolean> {
        if (signal?.aborted) return Promise.resolve(false);
        if (request.dedupe_key !== undefined) {
            const existing = stack.value.find(dialog => dialog.dedupe_key === request.dedupe_key);
            const registered = existing === undefined ? undefined : pending.get(existing.id);
            if (registered !== undefined) return registered.answer;
        }
        const id = ++next_id;
        const on_abort = () => resolve(id, false);
        let finish!: (confirmed: boolean) => void;
        const answer = new Promise<boolean>(settle => { finish = settle; });
        pending.set(id, { answer, finish: confirmed => {
            signal?.removeEventListener('abort', on_abort);
            finish(confirmed);
        } });
        signal?.addEventListener('abort', on_abort, { once: true });
        stack.value = [...stack.value, { ...request, id }];
        return answer;
    }

    onScopeDispose(() => {
        for (const id of pending.keys()) resolve(id, false);
    });

    return { active, request_confirmation, resolve };
});
