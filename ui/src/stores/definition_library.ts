// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { MachineDefinition, MachineSummary, TemplateSummary } from '@shared-types/generated';
import { use_services } from '../services';
import { read_preference, write_preference } from '../services/local_preferences';
import type { ServiceResult } from '../services/result';

/** Where the lists stand. `offline` shows the cached list, read-only. */
export type LibraryLoadState = 'idle' | 'loading' | 'ready' | 'offline' | 'failed';

/** Preference key of the machine this viewer works on. */
const ACTIVE_KEY = 'active_machine_id';

/** A string. */
function is_text(value: unknown): value is string {
    return typeof value === 'string';
}

/** The saved machines, the templates and the machine being worked on. */
export const use_definition_library_store = defineStore('definition_library', () => {
    const services = use_services();
    const summaries = shallowRef<readonly MachineSummary[]>([]);
    const templates = shallowRef<readonly TemplateSummary[]>([]);
    const load_state = ref<LibraryLoadState>('idle');
    const error_message = ref<string | null>(null);
    const is_busy = ref(false);
    const chosen_id = ref<string | null>(read_preference(ACTIVE_KEY, is_text));

    /** The chosen machine, when it still exists. */
    const active_summary = computed(() => summaries.value.find(item => item.id === chosen_id.value) ?? null);
    const is_read_only = computed(() => load_state.value === 'offline');

    /** Loads machines and templates; shows the cached machine list when the server cannot be reached. */
    async function refresh(): Promise<void> {
        load_state.value = 'loading';
        error_message.value = null;
        const [machines, found] = await Promise.all([services.definitions.list(), services.definitions.list_templates()]);
        if (found.is_ok) {
            templates.value = found.value.items;
        }
        if (machines.is_ok) {
            summaries.value = machines.value.items;
            load_state.value = found.is_ok ? 'ready' : 'failed';
            error_message.value = found.is_ok ? null : found.error.message;
            await services.library_cache.save(machines.value.items);
            return;
        }
        error_message.value = machines.error.message;
        const cached = await services.library_cache.load();
        summaries.value = cached ?? [];
        load_state.value = cached === null ? 'failed' : 'offline';
    }

    /** Chooses the machine to work on (kept in this browser). */
    function activate(machine_id: string): boolean {
        if (!summaries.value.some(item => item.id === machine_id)) {
            return false;
        }
        chosen_id.value = machine_id;
        write_preference(ACTIVE_KEY, machine_id);
        return true;
    }

    /** Runs one change, reloads and reports its failure. */
    async function change<T>(run: () => Promise<ServiceResult<T>>): Promise<T | null> {
        if (is_busy.value || is_read_only.value) {
            return null;
        }
        is_busy.value = true;
        try {
            const result = await run();
            await refresh();
            if (!result.is_ok) {
                error_message.value = result.error.message;
                return null;
            }
            return result.value;
        } finally {
            is_busy.value = false;
        }
    }

    /** Selects a machine just created. */
    function adopt(created: MachineDefinition | null): string | null {
        if (created === null) {
            return null;
        }
        activate(created.machine_id);
        return created.machine_id;
    }

    /** Creates a machine from a template and selects it. */
    async function create_from_template(parameters: { template_id: string; name: string; create_board?: boolean }): Promise<string | null> {
        return adopt(await change(() => services.definitions.create_from_template(parameters)));
    }

    /** Copies a machine and selects the copy. */
    async function duplicate(parameters: { machine_id: string; name: string }): Promise<string | null> {
        return adopt(await change(() => services.definitions.duplicate(parameters)));
    }

    /** Deletes a machine. */
    async function remove(machine_id: string): Promise<boolean> {
        const done = await change(async () => {
            const result = await services.definitions.remove(machine_id);
            return result.is_ok ? { is_ok: true as const, value: true } : result;
        });
        return done === true;
    }

    /** Whether the template picker is wanted (set by the library panel and the command palette). */
    const is_picking = ref(false);

    return {
        is_picking, summaries, templates, load_state, error_message, is_busy, is_read_only, active_summary,
        refresh, activate, create_from_template, duplicate, remove,
    };
});
