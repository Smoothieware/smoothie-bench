// External
import { defineStore } from 'pinia';
import { ref, shallowRef } from 'vue';

// Ours
import type { DesignEvaluation, DesignRequest } from '@shared-types/generated';
import { use_services } from '../services';

const EVALUATE_DELAY_MS = 150;

/** Synchronizes the visible preview with the latest answers. */
export const use_wizard_evaluation = defineStore('wizard_evaluation', () => {
    const { design: server } = use_services();
    const result = shallowRef<DesignEvaluation | null>(null);
    const is_stale = ref(false);
    const failure = ref<string | null>(null);
    let timer: ReturnType<typeof setTimeout> | null = null;
    let latest: AbortController | null = null;

    /** Batches field edits and aborts in-flight evaluation of superseded answers. */
    function schedule(body: DesignRequest | null): void {
        latest?.abort();
        if (timer !== null) clearTimeout(timer);
        failure.value = null;
        if (body === null) {
            is_stale.value = false;
            result.value = null;
            return;
        }
        is_stale.value = true;
        const controller = new AbortController();
        latest = controller;
        timer = setTimeout(() => {
            void run(body, controller);
        }, EVALUATE_DELAY_MS);
    }

    /** Applies only the response for an answer copy that is still active. */
    async function run(body: DesignRequest, controller: AbortController): Promise<void> {
        const evaluated = await server.evaluate(body, controller.signal);
        if (controller.signal.aborted) return;
        if (!evaluated.is_ok) {
            failure.value = evaluated.error.message;
            return;
        }
        result.value = evaluated.value;
        is_stale.value = false;
    }

    return { result, is_stale, failure, schedule };
});
