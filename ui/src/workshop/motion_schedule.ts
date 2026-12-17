/*
 * The one scheduler for recurring machine snapshot reads. It owns the answer to "which reads may start now". It has no
 * timers, no network and no Vue: the page's tick asks `plan`, starts what it returns and reports back with `finish`.
 * A clock is injected so a test can run thirty seconds of twelve slow machines in a blink.
 */

/** Tunable limits. The defaults are the plan's budgets. */
export interface MotionLimits {
    /** Most snapshot reads in flight at once, retired ones included. */
    max_active: number;
    /** Gap between two reads of an active machine. */
    period_ms: number;
    /** Gap for a confirmed quiet machine nobody is looking at. */
    quiet_period_ms: number;
    /** How long a machine must be quiet before the slow gap applies. */
    quiet_after_ms: number;
    /** A read older than this is told to abort (it still occupies its slot until it settles). */
    deadline_ms: number;
    /** Gaps after the first, second, third and later failures. */
    backoff_ms: readonly number[];
}

export const DEFAULT_LIMITS: MotionLimits = { max_active: 4, period_ms: 250, quiet_period_ms: 1000, quiet_after_ms: 5000, deadline_ms: 5000, backoff_ms: [500, 1000, 2000, 5000] };

/** One machine that wants reading, with what identifies the thing it is bound to. */
export interface MotionEntry {
    id: string;
    /** The smallest complete identity of what is read: for example the board session. A change resets backoff and drops the old reply. */
    binding: string;
}

/** The right to run one read. A completion applies only while the ticket is still the entry's current one. */
export interface MotionTicket {
    readonly id: string;
    readonly serial: number;
    readonly revision: number;
    readonly started_at: number;
}

/** How a read ended. Only a transport failure or a structured refusal marked retryable is tried again by itself. */
export type MotionOutcome = 'ok' | 'transport' | 'refused_retryable' | 'refused' | 'invalid' | 'aborted';

interface Entry {
    id: string;
    binding: string;
    revision: number;
    next_due: number;
    failures: number;
    active: MotionTicket | null;
    is_abort_marked: boolean;
    quiet_since: number | null;
    /** True after a non-retryable ending: the entry waits for activity or a new binding. */
    is_held: boolean;
}

/** What one tick decided. */
export interface MotionPlan {
    start: MotionTicket[];
    abort: MotionTicket[];
}

/** Counts the development counters read. */
export interface MotionStats {
    active: number;
    retired: number;
    ignored_completions: number;
}

/** Decides which machine snapshot reads may start, fairly and within a fixed concurrency. */
export class MotionSchedule {
    private readonly entries = new Map<string, Entry>();
    private order: string[] = [];
    private cursor = 0;
    private serial = 0;
    /** Tickets of removed or rebound entries that are still settling. They keep their slot. */
    private readonly retired = new Map<number, MotionTicket>();
    private readonly retired_abort = new Set<number>();
    private is_background_next = false;
    private ignored = 0;
    private readonly limits: MotionLimits;

    public constructor(private readonly clock: () => number, limits: Partial<MotionLimits> = {}) {
        this.limits = { ...DEFAULT_LIMITS, ...limits };
    }

    /** Reads currently occupying a slot, including retired ones that have not settled. */
    public get active_count(): number {
        let count = this.retired.size;
        for (const entry of this.entries.values()) if (entry.active !== null) count++;
        return count;
    }

    /** Development counters. */
    public stats(): MotionStats {
        return { active: this.active_count, retired: this.retired.size, ignored_completions: this.ignored };
    }

    /**
     * Brings the schedule in line with the machines that want reading, in their stable order. A machine that disappeared
     * or whose binding changed gives up its ticket (which stays counted until it settles). A repeated list with the
     * same bindings changes nothing, so backoff survives a directory refresh.
     */
    public reconcile(wanted: readonly MotionEntry[]): void {
        const now = this.clock();
        const present = new Set(wanted.map(entry => entry.id));
        for (const [id, entry] of this.entries) {
            if (present.has(id)) continue;
            this.retire(entry);
            this.entries.delete(id);
        }
        for (const { id, binding } of wanted) {
            const entry = this.entries.get(id);
            if (entry === undefined) {
                this.entries.set(id, { id, binding, revision: 1, next_due: now, failures: 0, active: null, is_abort_marked: false, quiet_since: null, is_held: false });
                continue;
            }
            if (entry.binding === binding) continue;
            this.retire(entry);
            entry.binding = binding;
            entry.revision++;
            entry.next_due = now;
            entry.failures = 0;
            entry.is_held = false;
            entry.quiet_since = null;
        }
        // One stable rotation: survivors keep their place, newcomers join at the end, a reorder of the wanted list does not restart it.
        const survivors = this.order.filter(id => this.entries.has(id));
        const known = new Set(survivors);
        const joined = wanted.map(entry => entry.id).filter(id => !known.has(id));
        const before = this.order[this.cursor % Math.max(1, this.order.length)];
        this.order = [...survivors, ...joined];
        const kept = before === undefined ? -1 : this.order.indexOf(before);
        this.cursor = this.order.length === 0 ? 0 : kept >= 0 ? kept : this.cursor % this.order.length;
    }

    /** Something happened to a machine (a board event, selection, command or motion): read it at the active pace again. */
    public note_activity(id: string): void {
        const entry = this.entries.get(id);
        if (entry === undefined) return;
        entry.quiet_since = null;
        entry.is_held = false;
        entry.next_due = Math.min(entry.next_due, this.clock());
    }

    /** Reports whether the last reading showed the machine standing still. */
    public note_quiet(id: string, is_quiet: boolean): void {
        const entry = this.entries.get(id);
        if (entry === undefined) return;
        if (!is_quiet) entry.quiet_since = null;
        else if (entry.quiet_since === null) entry.quiet_since = this.clock();
    }

    /** A hidden tab: every read is told to stop and nothing starts until `resume`. */
    public suspend(): MotionTicket[] {
        const aborts: MotionTicket[] = [];
        for (const entry of this.entries.values()) {
            if (entry.active !== null && !entry.is_abort_marked) { entry.is_abort_marked = true; aborts.push(entry.active); }
        }
        for (const [serial, ticket] of this.retired) {
            if (!this.retired_abort.has(serial)) { this.retired_abort.add(serial); aborts.push(ticket); }
        }
        return aborts;
    }

    /** Back from hidden: everything is due at once, but the capacity limit and the focused-first rule still hold. */
    public resume(): void {
        const now = this.clock();
        for (const entry of this.entries.values()) { entry.next_due = now; entry.is_held = false; }
    }

    /** Decides what starts now and what must be told to abort. Marks every started read active before returning. */
    public plan(focused: string | null): MotionPlan {
        const now = this.clock();
        const abort: MotionTicket[] = [];
        for (const entry of this.entries.values()) {
            const ticket = entry.active;
            if (ticket === null || entry.is_abort_marked || now - ticket.started_at < this.limits.deadline_ms) continue;
            entry.is_abort_marked = true;
            abort.push(ticket);
        }
        for (const [serial, ticket] of this.retired) {
            if (this.retired_abort.has(serial) || now - ticket.started_at < this.limits.deadline_ms) continue;
            this.retired_abort.add(serial);
            abort.push(ticket);
        }
        const start: MotionTicket[] = [];
        let capacity = Math.max(0, this.limits.max_active - this.active_count);
        const is_due = (entry: Entry | undefined): entry is Entry => entry !== undefined && entry.active === null && !entry.is_held && entry.next_due <= now;
        const focus = focused === null ? undefined : this.entries.get(focused);
        const is_focus_due = is_due(focus);
        const next_background = this.next_background_due(now, focused);
        if (capacity > 0 && is_focus_due) {
            // With one slot and both due, focus and background take turns.
            const yields = capacity === 1 && next_background && this.is_background_next;
            if (!yields) {
                start.push(this.activate(focus, now));
                capacity--;
                if (capacity === 0 && next_background) this.is_background_next = true;
            }
        }
        let examined = 0;
        while (capacity > 0 && examined < this.order.length) {
            const id = this.order[this.cursor % this.order.length];
            this.cursor = (this.cursor + 1) % this.order.length;
            examined++;
            if (id === undefined || id === focused) continue;
            const entry = this.entries.get(id);
            if (!is_due(entry)) continue;
            start.push(this.activate(entry, now));
            capacity--;
            this.is_background_next = false;
        }
        return { start, abort };
    }

    /** Whether any background machine is due and idle (the cursor does not move). */
    private next_background_due(now: number, focused: string | null): boolean {
        for (const entry of this.entries.values()) {
            if (entry.id !== focused && entry.active === null && !entry.is_held && entry.next_due <= now) return true;
        }
        return false;
    }

    private activate(entry: Entry, now: number): MotionTicket {
        const ticket: MotionTicket = { id: entry.id, serial: ++this.serial, revision: entry.revision, started_at: now };
        entry.active = ticket;
        entry.is_abort_marked = false;
        return ticket;
    }

    /** Whether a reply that comes back with this ticket may still change anything. */
    public is_current(ticket: MotionTicket): boolean {
        const entry = this.entries.get(ticket.id);
        return entry !== undefined && entry.active === ticket && entry.revision === ticket.revision;
    }

    /** Whether the machine's binding is still the one the ticket was started for (the slot may already be released). */
    public is_same_binding(ticket: MotionTicket): boolean {
        const entry = this.entries.get(ticket.id);
        return entry !== undefined && entry.revision === ticket.revision;
    }

    /** Releases exactly this ticket and plans the next read from now, never from a backlog of missed deadlines. */
    public finish(ticket: MotionTicket, outcome: MotionOutcome): void {
        if (this.retired.delete(ticket.serial)) {
            this.retired_abort.delete(ticket.serial);
            this.ignored++;
            return;
        }
        const entry = this.entries.get(ticket.id);
        if (entry === undefined || entry.active !== ticket) { this.ignored++; return; }
        const now = this.clock();
        entry.active = null;
        entry.is_abort_marked = false;
        if (outcome === 'ok') {
            entry.failures = 0;
            const is_slow = entry.quiet_since !== null && now - entry.quiet_since >= this.limits.quiet_after_ms && !this.is_focus(entry.id);
            entry.next_due = now + (is_slow ? this.limits.quiet_period_ms : this.limits.period_ms);
        } else if (outcome === 'transport' || outcome === 'refused_retryable') {
            entry.failures++;
            entry.next_due = now + (this.limits.backoff_ms[Math.min(entry.failures, this.limits.backoff_ms.length) - 1] ?? 5000);
        } else if (outcome === 'aborted') {
            entry.next_due = now;
        } else {
            // A refusal that is not retryable, or data that cannot be read: wait for activity or a new binding.
            entry.is_held = true;
        }
    }

    private focused_id: string | null = null;
    /** Remembers which machine is focused, so a focused machine never drops to the slow pace. */
    public set_focus(id: string | null): void { this.focused_id = id; }
    private is_focus(id: string): boolean { return this.focused_id === id; }

    /** Gives up the entry's ticket so it keeps its slot until its promise settles. */
    private retire(entry: Entry): void {
        const ticket = entry.active;
        if (ticket === null) return;
        this.retired.set(ticket.serial, ticket);
        if (entry.is_abort_marked) this.retired_abort.add(ticket.serial);
        entry.active = null;
        entry.is_abort_marked = false;
    }

    /** Tickets that must be told to abort because their entry was retired (for the caller to cancel their requests). */
    public retired_tickets(): MotionTicket[] { return [...this.retired.values()]; }
}
