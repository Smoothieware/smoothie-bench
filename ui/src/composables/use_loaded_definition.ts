// External
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import type { SessionView } from '@shared-types/generated';
import { use_services } from '../services';
import { use_definition_editor_store } from '../stores/definition_editor';

/** Tracks the live session that uses the definition open in the machine builder. */
export function use_loaded_definition() {
    const { api, ws } = use_services();
    const editor = use_definition_editor_store();
    const live = shallowRef<SessionView | null>(null);
    const issue = ref('');
    const is_reloading = ref(false);
    const machine_id = computed(() => editor.definition?.machine_id ?? null);
    const can_reload = computed(() => live.value?.state === 'held' || live.value?.state === 'waiting_for_board');
    const is_older = computed(() => live.value?.machine_revision != null && live.value.machine_revision < editor.revision);
    let reload_request: AbortController | null = null;

    watch([machine_id, () => editor.revision], ([id], _, on_cleanup) => {
        const lookup = new AbortController();
        let unsubscribe: (() => void) | undefined;
        on_cleanup(() => {
            lookup.abort();
            unsubscribe?.();
        });
        if (live.value?.machine_id !== id) {
            live.value = null;
            issue.value = '';
            reload_request?.abort();
        }
        if (id === null) return;
        void api.list_sessions(lookup.signal).then(result => {
            if (lookup.signal.aborted || !result.is_ok) return;
            const session = result.value.items.find(item => item.kind === 'live' && item.machine_id === id);
            live.value = session ?? null;
            if (session === undefined) return;
            unsubscribe = ws.subscribe({ kind: 'machine_state', session_id: session.id, hz: 1 }, {
                on_snapshot: snapshot => {
                    const current = live.value;
                    if (lookup.signal.aborted || current?.id !== session.id) return;
                    live.value = {
                        ...current,
                        machine_revision: snapshot.session.machine_revision,
                        state: snapshot.session.state,
                    };
                },
            });
        });
    }, { immediate: true });

    async function reload(): Promise<void> {
        const current = live.value;
        if (current === null || !can_reload.value || is_reloading.value) return;
        const request = new AbortController();
        reload_request = request;
        issue.value = '';
        is_reloading.value = true;
        try {
            const result = await api.reload_definition(current.id, request.signal);
            if (request.signal.aborted) return;
            if (!result.is_ok) {
                issue.value = result.error.message;
                return;
            }
            const updated = await api.get_session(current.id, request.signal);
            if (updated.is_ok && !request.signal.aborted && live.value?.id === current.id) {
                const current_revision = live.value.machine_revision ?? 0;
                if ((updated.value.machine_revision ?? 0) >= current_revision) live.value = updated.value;
            }
        } finally {
            reload_request = null;
            is_reloading.value = false;
        }
    }

    onBeforeUnmount(() => reload_request?.abort());
    return { live, can_reload, is_older, issue, is_reloading, reload };
}
