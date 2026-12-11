// External
import { computed, ref, shallowRef, watch } from 'vue';

// Ours
import { use_services } from '../services';
import type { RevisionedDesignAdvice } from '../services/DesignService';
import { use_definition_editor_store } from '../stores/definition_editor';

/** Loads wizard advice for the exact saved revision visible in the expert builder. */
export function use_saved_design_advice() {
    const editor = use_definition_editor_store();
    const { design } = use_services();
    const machine_id = computed(() => editor.definition?.design == null ? null : editor.definition.machine_id);
    const report = shallowRef<RevisionedDesignAdvice | null>(null);
    const issue = ref('');
    const refresh = ref(0);
    const is_loading = ref(false);
    const is_stale = computed(() => report.value !== null && report.value.revision !== editor.revision);
    const advice = computed(() => is_stale.value ? null : report.value?.value ?? null);
    const can_reload = computed(() => editor.is_editable && !editor.is_dirty);

    watch([machine_id, () => editor.revision, refresh], async ([id], _, on_cleanup) => {
        report.value = null;
        issue.value = '';
        is_loading.value = id !== null;
        if (id === null) return;
        const request = new AbortController();
        on_cleanup(() => request.abort());
        const result = await design.saved_advice(id, request.signal);
        if (request.signal.aborted) return;
        is_loading.value = false;
        if (result.is_ok) report.value = result.value;
        else issue.value = result.error.message;
    }, { immediate: true });

    /** Retries the advice read after a transport error. */
    function retry(): void {
        refresh.value += 1;
    }

    /** Refreshes the underlying definition once the working copy is safe to replace. */
    async function reload_machine(): Promise<void> {
        if (machine_id.value !== null && can_reload.value) await editor.load(machine_id.value);
    }

    return { advice, is_stale, is_loading, issue, can_reload, retry, reload_machine };
}
