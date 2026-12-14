// External
import { defineStore } from 'pinia';
import { computed, onScopeDispose, shallowRef } from 'vue';

// Ours
import type { JobView } from '@shared-types/generated';
import { use_services } from '../services';
import { bench_sound } from '../sound';

/** Tracks running jobs globally, including jobs started in another client. */
export const use_jobs_store = defineStore('jobs', () => {
    const services = use_services();
    const active = shallowRef(new Map<string, JobView>());
    const running_count = computed(() => active.value.size);
    let cleanup: (() => void) | null = null;
    let readback: AbortController | null = null;
    const updates_during_read = new Map<string, JobView>();

    /** Updates the running set using the latest state of one job. */
    function apply(jobs: Map<string, JobView>, job: JobView): void {
        if (job.state === 'running') jobs.set(job.job_id, job);
        else jobs.delete(job.job_id);
    }

    /** Replaces the running set, retaining updates received while the request was in flight. */
    async function refresh(): Promise<void> {
        readback?.abort();
        const request = new AbortController();
        readback = request;
        updates_during_read.clear();
        const reply = await services.system.running_jobs(request.signal);
        if (request.signal.aborted) return;
        if (reply.is_ok) {
            const jobs = new Map(reply.value.items.map(job => [job.job_id, job]));
            for (const job of updates_during_read.values()) apply(jobs, job);
            active.value = jobs;
        }
        updates_during_read.clear();
        readback = null;
    }

    /** Registers the app-wide job subscription and releases it with the app. */
    function follow(): () => void {
        if (cleanup !== null) return cleanup;
        const unsubscribe = services.ws.subscribe({ kind: 'jobs' }, {
            on_job: job => {
                if (readback !== null) updates_during_read.set(job.job_id, job);
                const jobs = new Map(active.value);
                if (jobs.has(job.job_id) && (job.state === 'done' || job.state === 'failed')) bench_sound.play(job.state === 'done' ? 'success' : 'error');
                apply(jobs, job);
                active.value = jobs;
            },
            on_gap: () => { void refresh(); },
        });
        const unsubscribe_state = services.ws.on_state(state => {
            if (state === 'open') void refresh();
        });
        void refresh();
        cleanup = () => {
            unsubscribe();
            unsubscribe_state();
            readback?.abort();
            readback = null;
            updates_during_read.clear();
            cleanup = null;
        };
        return cleanup;
    }

    onScopeDispose(() => cleanup?.());

    return { running_count, follow };
});
