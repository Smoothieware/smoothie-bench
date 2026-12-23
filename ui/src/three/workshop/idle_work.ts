/**
 * Work that can wait for a quiet moment: jobs run when the browser reports idle time (or after a short timeout where it
 * cannot), one per callback while time remains, so costly refinements never sit inside a frame or a click. A job is keyed:
 * scheduling the same key again replaces the waiting job (the newest request wins), which also makes it cancellable.
 */

/** What a job sees: how many milliseconds of the idle period remain. */
export interface IdleBudget { timeRemaining: () => number }

type IdleRequest = (callback: (budget: IdleBudget) => void, options: { timeout: number }) => number;

/** Leaves this much of an idle period unused, so input arriving at its end still finds the main thread free. */
const SPARE_MS = 2;
/** A job never waits longer than this for idle time (a busy page still gets its refinement). */
const TIMEOUT_MS = 400;

export class IdleWork {
    private readonly jobs = new Map<string, () => void>();
    private readonly delays = new Map<string, ReturnType<typeof setTimeout>>();
    private handle: number | null = null;
    private readonly request: IdleRequest;
    private readonly cancel_request: (handle: number) => void;

    /** The clock-free fallback (a 16 ms timer) is used where `requestIdleCallback` does not exist, for example in tests. */
    public constructor(request?: IdleRequest, cancel?: (handle: number) => void) {
        const host = globalThis as unknown as { requestIdleCallback?: IdleRequest; cancelIdleCallback?: (handle: number) => void };
        this.request = request ?? host.requestIdleCallback?.bind(globalThis) ?? ((callback): number => window.setTimeout(() => callback({ timeRemaining: () => 16 }), 16));
        this.cancel_request = cancel ?? host.cancelIdleCallback?.bind(globalThis) ?? ((handle): void => window.clearTimeout(handle));
    }

    /** Queues a job under a key, replacing any job waiting under the same key. */
    public schedule(key: string, job: () => void, quiet_ms = 0): void {
        this.cancel(key);
        if (quiet_ms > 0) {
            this.delays.set(key, setTimeout(() => {
                this.delays.delete(key);
                this.schedule(key, job);
            }, quiet_ms));
            return;
        }
        this.jobs.set(key, job);
        this.handle ??= this.request(budget => this.run(budget), { timeout: TIMEOUT_MS });
    }

    /** Drops a waiting job. */
    public cancel(key: string): void {
        const delay = this.delays.get(key);
        if (delay !== undefined) {
            clearTimeout(delay);
            this.delays.delete(key);
        }
        this.jobs.delete(key);
    }

    /** Number of waiting jobs (for development counters and tests). */
    public get pending(): number { return this.jobs.size + this.delays.size; }

    private run(budget: IdleBudget): void {
        this.handle = null;
        // At least one job per callback, so a page that is never idle still makes progress after the timeout.
        let is_first = true;
        for (const [key, job] of this.jobs) {
            if (!is_first && budget.timeRemaining() <= SPARE_MS) break;
            this.jobs.delete(key);
            job();
            is_first = false;
        }
        if (this.jobs.size > 0) this.handle = this.request(next => this.run(next), { timeout: TIMEOUT_MS });
    }

    public dispose(): void {
        for (const delay of this.delays.values()) clearTimeout(delay);
        this.delays.clear();
        this.jobs.clear();
        if (this.handle !== null) this.cancel_request(this.handle);
        this.handle = null;
    }
}
