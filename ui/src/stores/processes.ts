// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { ProcessStatus } from '@shared-types/generated';
import { use_services } from '../services';

/** How often the server samples its processes. */
export const PROCESS_PERIOD_MS = 2000;

/** The bench's processes. */
export const use_processes_store = defineStore('processes', () => {
    const services = use_services();
    const processes = shallowRef<readonly ProcessStatus[]>([]);
    const error = ref<string | null>(null);
    const is_all_running = computed(() => processes.value.length !== 0
        && processes.value.every(process => process.state === 'running'));
    // A stopped process is a machine switched off, not a fault; starting is on its way up.
    const has_process_problem = computed(() => processes.value.some(process => ['restarting', 'crashed', 'failed'].includes(process.state)));
    const followers = new Set<symbol>();
    let timer: ReturnType<typeof setInterval> | null = null;
    let unsubscribe: (() => void) | null = null;
    let is_loading = false;

    /** Reads the list; an answer still pending is not asked twice. */
    async function load(): Promise<void> {
        if (is_loading) return;
        is_loading = true;
        const result = await services.system.processes();
        if (result.is_ok) processes.value = result.value.items;
        error.value = result.is_ok ? null : result.error.message;
        is_loading = false;
    }

    /** Reads now and every sample period; call the result to stop. */
    function follow(): () => void {
        const follower = Symbol();
        followers.add(follower);
        if (timer === null) {
            unsubscribe = services.ws.subscribe({ kind: 'processes' }, {
                on_process_status: process => {
                    processes.value = processes.value.some(item => item.process_id === process.process_id)
                        ? processes.value.map(item => item.process_id === process.process_id ? process : item)
                        : [...processes.value, process];
                },
                on_gap: () => { void load(); },
            });
            void load();
            timer = setInterval(() => void load(), PROCESS_PERIOD_MS);
        }
        return () => {
            if (!followers.delete(follower) || followers.size !== 0 || timer === null) return;
            clearInterval(timer);
            timer = null;
            unsubscribe?.();
            unsubscribe = null;
        };
    }

    /** Restarts one process; a refusal is shown. */
    async function restart(process_id: string): Promise<void> {
        const result = await services.system.restart_process(process_id);
        await load();
        if (!result.is_ok) error.value = result.error.message;
    }

    return { processes, error, is_all_running, has_process_problem, load, follow, restart };
});
