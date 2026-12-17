// Ours
import type { ProgramDrafts, StoredProgramDraft } from '../persistence/program_drafts';
import { draft_row, is_dirty } from './program_draft';
import type { ProgramDraft } from './program_draft';

/** A draft is stored once typing has paused this long. */
export const QUIET_MS = 1000;
/** Uninterrupted typing is stored at least this often. */
export const LONGEST_WAIT_MS = 5000;

interface Pending { quiet: ReturnType<typeof setTimeout>; since_ms: number }

/** What the saver needs from its owner. */
export interface DraftSaverOptions {
    storage: ProgramDrafts;
    workshop_id: string;
    tab_id: string;
    /** Another tab had changed the recovery row: both versions are kept, and this is theirs. */
    on_branch: (draft: ProgramDraft, other: StoredProgramDraft) => void;
}

/**
 * Keeps the recovery rows of program documents. Writes of one document run one after another, so a slow early write
 * can neither replace a later one nor bring back a row that was removed after it.
 */
export class DraftSaver {
    private readonly timers = new Map<string, Pending>();
    private readonly queues = new Map<string, Promise<unknown>>();
    private readonly forgotten = new Set<string>();

    /** Creates the saver. */
    public constructor(private readonly options: DraftSaverOptions) {}

    /** Notes a change of a document and plans its save. */
    public touch(draft: ProgramDraft): void {
        this.forgotten.delete(draft.key);
        draft.local = 'saving';
        const now = Date.now();
        const pending = this.timers.get(draft.key);
        if (pending !== undefined) clearTimeout(pending.quiet);
        const since_ms = pending?.since_ms ?? now;
        const delay = Math.max(0, Math.min(QUIET_MS, since_ms + LONGEST_WAIT_MS - now));
        this.timers.set(draft.key, { since_ms, quiet: setTimeout(() => { void this.flush(draft); }, delay) });
    }

    /** Stores the document now if it changed since its last save. A document equal to its card file needs no row. */
    public flush(draft: ProgramDraft): Promise<void> {
        this.cancel(draft);
        if (draft.local === 'unchanged' || draft.local === 'saved') return this.settled(draft);
        return this.enqueue(draft, async () => {
            if (this.forgotten.has(draft.key)) return;
            if (!is_dirty(draft)) { await this.drop(draft); if (!is_dirty(draft)) draft.local = 'unchanged'; return; }
            const row = draft_row(draft, { workshop_id: this.options.workshop_id, tab_id: this.options.tab_id, now_ms: Date.now() });
            const result = await this.options.storage.save(row, draft.stored);
            if (result.kind === 'branched') {
                draft.draft_id = result.draft_id;
                this.options.on_branch(draft, result.other);
            }
            if (result.kind === 'failed') {
                if (draft.revision === row.revision) draft.local = 'failed';
                return;
            }
            draft.stored = result.version;
            draft.saved_at_ms = row.saved_at_ms;
            // Newer typing is still waiting for its own save.
            if (draft.revision === row.revision) draft.local = 'saved';
        });
    }

    /**
     * Removes the recovery row after every write already on its way. Answers false when another tab has since stored a
     * newer version there, which is kept.
     */
    public async forget(draft: ProgramDraft): Promise<boolean> {
        this.cancel(draft);
        this.forgotten.add(draft.key);
        let is_gone = true;
        await this.enqueue(draft, async () => {
            if (this.forgotten.has(draft.key)) is_gone = await this.drop(draft);
        });
        return is_gone;
    }

    /** Resolves when the writes already started for a document have ended. */
    public async settled(draft: ProgramDraft): Promise<void> {
        await this.queues.get(draft.key);
    }

    /** Removes the row this tab knows about. */
    private async drop(draft: ProgramDraft): Promise<boolean> {
        const result = await this.options.storage.remove(draft.draft_id, draft.stored, this.options.tab_id);
        if (result !== 'failed') draft.stored = null;
        return result !== 'kept';
    }

    /** Runs an operation after the earlier ones of the same document. */
    private enqueue(draft: ProgramDraft, operation: () => Promise<void>): Promise<void> {
        const before = this.queues.get(draft.key) ?? Promise.resolve();
        const run = before.then(operation);
        this.queues.set(draft.key, run);
        return run.finally(() => { if (this.queues.get(draft.key) === run) this.queues.delete(draft.key); });
    }

    /** Stops a planned save. */
    private cancel(draft: ProgramDraft): void {
        const pending = this.timers.get(draft.key);
        if (pending !== undefined) clearTimeout(pending.quiet);
        this.timers.delete(draft.key);
    }
}
