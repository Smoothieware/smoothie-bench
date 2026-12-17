// External
import { ref } from 'vue';

/** The failures the workshop explains in the player's words. */
export type FailureKind = 'placement_rejected' | 'revision_conflict' | 'lost_reply' | 'board_changed' | 'stale_stock' | 'storage_unavailable' | 'graphics_lost' | 'connection_lost' | 'other';

/** One message the player sees, with what to do next. */
export interface Feedback {
    kind: FailureKind;
    text: string;
    next: string;
    /** Where it belongs: a row of the room, a machine, or the whole workshop. */
    scope: string;
    at: number;
}

const WORDS: Record<FailureKind, { text: string; next: string }> = {
    placement_rejected: { text: 'That does not fit there.', next: 'Try another spot.' },
    revision_conflict: { text: 'The workshop changed while you were working.', next: 'It was refreshed; try again.' },
    lost_reply: { text: 'The workshop did not answer.', next: 'Check the result before repeating.' },
    board_changed: { text: 'The board was restarted or replaced.', next: 'Power it on again.' },
    stale_stock: { text: 'That stock was already used.', next: 'Pick a fresh piece.' },
    storage_unavailable: { text: 'Your workshop cannot be saved right now.', next: 'Changes stay in this tab; free space or reload.' },
    graphics_lost: { text: 'The 3D view was interrupted.', next: 'Restoring the workshop view; use Rebuild view if it stays blank.' },
    connection_lost: { text: 'The connection to the bench was lost.', next: 'Reconnecting automatically.' },
    other: { text: 'Something went wrong.', next: 'Try again.' },
};
const DEDUPE_MS = 3000;

/** Turns any thrown or returned failure into a kind, without showing raw internals. */
export function normalize_failure(error: unknown): FailureKind {
    const text = error instanceof Error ? error.message.toLowerCase() : typeof error === 'string' ? error.toLowerCase() : typeof error === 'object' && error !== null ? JSON.stringify(error).toLowerCase() : '';
    if (text.includes('revision') || text.includes('conflict')) return 'revision_conflict';
    if (text.includes('placement') || text.includes('does not fit') || text.includes('rejected')) return 'placement_rejected';
    if (text.includes('quota') || text.includes('storage') || text.includes('indexeddb')) return 'storage_unavailable';
    if (text.includes('session') || text.includes('generation') || text.includes('board')) return 'board_changed';
    if (text.includes('stock') || text.includes('tile')) return 'stale_stock';
    if (text.includes('abort') || text.includes('timeout') || text.includes('network') || text.includes('fetch')) return 'lost_reply';
    return 'other';
}

/** The one place failures are announced: the same failure for the same scope is shown once per three seconds. */
export function use_action_feedback(clock: () => number = () => performance.now()) {
    const current = ref<Feedback | null>(null);
    /** What assistive technology reads; a plain string so it can sit in a live region as a text node. */
    const live_text = ref('');
    const last = new Map<string, number>();
    /** Reports a failure; returns whether it was shown (false when it repeats within the dedupe window). */
    function report(kind: FailureKind, scope = 'workshop'): boolean {
        const now = clock();
        const key = `${scope}:${kind}`;
        const before = last.get(key);
        if (before !== undefined && now - before < DEDUPE_MS) return false;
        last.set(key, now);
        const words = WORDS[kind];
        current.value = { kind, text: words.text, next: words.next, scope, at: now };
        live_text.value = `${words.text} ${words.next}`;
        return true;
    }
    /** Clears what is shown (the player dismissed it, or the thing it was about recovered). */
    function clear(kind?: FailureKind): void {
        if (kind === undefined || current.value?.kind === kind) { current.value = null; live_text.value = ''; }
    }
    return { current, live_text, report, clear };
}

/** An operation's identity: the smallest complete tuple of what it acts on, plus a local serial, so a late reply for an older operation is dropped. */
export class OperationTickets {
    private serial = 0;
    private readonly latest = new Map<string, number>();
    /** Starts an operation on `target` and returns its ticket; any earlier ticket for the same target becomes stale. */
    public begin(target: string): { target: string; serial: number } {
        const serial = ++this.serial;
        this.latest.set(target, serial);
        return { target, serial };
    }
    /** Whether a reply for this ticket may still change anything. */
    public is_current(ticket: { target: string; serial: number }): boolean { return this.latest.get(ticket.target) === ticket.serial; }
    /** Ends the operation; later replies for it are stale. */
    public end(ticket: { target: string; serial: number }): void { if (this.is_current(ticket)) this.latest.delete(ticket.target); }
    /** How many operations are still pending. */
    public get pending(): number { return this.latest.size; }
}
