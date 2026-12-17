// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import { unique_id } from '../format/unique_id';
import { is_record } from '../services/guards';
import { PageDatabase } from './cached_page';

/** Where the text of a program document came from. It never grants permission to overwrite anything. */
export type DraftSource = 'card' | 'dropped' | 'sample' | 'recovered' | 'new';

/** One recoverable program document. Several documents may share one card path. */
export interface StoredProgramDraft {
    schema: 1;
    draft_id: string;
    workshop_id: string;
    /** Empty while the document has no destination. */
    board_id: string;
    /** Path on the card of `board_id`. */
    path: string;
    /** File name shown to the player. */
    name: string;
    source: DraftSource;
    /** Quoted tag of the card file the edits started from, or null without one. */
    base_etag: string | null;
    /** Exact text of that card file, or null for a file that is not on the card. */
    original: string | null;
    /** Exact text of the imported file, for documents that did not come from the card. */
    imported: string | null;
    /** Editor text. */
    text: string;
    /** Edit counter of the document. */
    revision: number;
    saved_at_ms: number;
    /** Tab that wrote this row. */
    executing_tab_id: string;
}

/** The exact stored version a tab last saw. */
export type DraftVersion = Pick<StoredProgramDraft, 'revision' | 'executing_tab_id'>;

/** What became of a save. */
export type DraftSave =
    | { kind: 'saved'; version: DraftVersion }
    /** Another tab changed the row: the text was kept under a new identity beside it. */
    | { kind: 'branched'; draft_id: string; version: DraftVersion; other: StoredProgramDraft }
    | { kind: 'failed' };

/** The browser's keeping of program documents. Failures are reported, never thrown: editing works without storage. */
export interface ProgramDrafts {
    /** Every document of a workshop, or null when storage did not answer. */
    list(workshop_id: string): Promise<StoredProgramDraft[] | null>;
    save(draft: StoredProgramDraft, seen: DraftVersion | null): Promise<DraftSave>;
    /** Removes the row only while it is the version that was seen (or a later one of the same tab). */
    remove(draft_id: string, seen: DraftVersion | null, tab_id: string): Promise<'removed' | 'kept' | 'failed'>;
}

const SOURCES: ReadonlySet<unknown> = new Set<DraftSource>(['card', 'dropped', 'sample', 'recovered', 'new']);
const is_text_or_null = (value: unknown): value is string | null => value === null || typeof value === 'string';

/** Whether a stored row is a document this version understands. */
export function is_stored_draft(value: unknown): value is StoredProgramDraft {
    return is_record(value) && value.schema === 1 && typeof value.draft_id === 'string' && typeof value.workshop_id === 'string'
        && typeof value.board_id === 'string' && typeof value.path === 'string' && typeof value.name === 'string' && SOURCES.has(value.source)
        && is_text_or_null(value.base_etag) && is_text_or_null(value.original) && is_text_or_null(value.imported)
        && typeof value.text === 'string' && Number.isSafeInteger(value.revision) && typeof value.saved_at_ms === 'number'
        && typeof value.executing_tab_id === 'string';
}

/** Plain copy with every field listed (IndexedDB cannot store reactive proxies). */
export function serialize_program_draft(draft: StoredProgramDraft): StoredProgramDraft {
    return {
        schema: 1, draft_id: draft.draft_id, workshop_id: draft.workshop_id, board_id: draft.board_id, path: draft.path, name: draft.name,
        source: draft.source, base_etag: draft.base_etag, original: draft.original, imported: draft.imported, text: draft.text,
        revision: draft.revision, saved_at_ms: draft.saved_at_ms, executing_tab_id: draft.executing_tab_id,
    };
}

/** Whether the stored row is still what this tab last saw or wrote. */
function is_expected(stored: StoredProgramDraft, seen: DraftVersion | null, tab_id: string): boolean {
    // Writes of one tab are queued per document, so a row of our own is never a conflict (a timed-out write may land late).
    return stored.executing_tab_id === tab_id
        || (seen !== null && stored.revision === seen.revision && stored.executing_tab_id === seen.executing_tab_id);
}

/** The table. The draft id alone is the primary key, so a document keeps its only local copy when its board or name changes. */
class ProgramDraftDatabase extends Dexie {
    public program_drafts!: Table<StoredProgramDraft, string>;

    /** Declares the table. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ program_drafts: 'draft_id, workshop_id, [workshop_id+board_id+path+draft_id]' });
    }
}

/** `ProgramDrafts` in IndexedDB. */
export class DexieProgramDrafts implements ProgramDrafts {
    private readonly database: PageDatabase<ProgramDraftDatabase>;

    /** Creates the storage; the database opens on first use. */
    public constructor(name = 'smoothie-bench-program-drafts') {
        this.database = new PageDatabase(() => new ProgramDraftDatabase(name));
    }

    /** Reads every document of a workshop. */
    public async list(workshop_id: string): Promise<StoredProgramDraft[] | null> {
        try {
            const rows: unknown[] = await this.database.run(database => database.program_drafts.where('workshop_id').equals(workshop_id).toArray());
            return rows.filter(is_stored_draft);
        } catch (error: unknown) {
            console.warn(`program_drafts.ts:list, browser storage is unavailable for ${workshop_id}`, error);
            return null;
        }
    }

    /** Stores a document, or keeps it beside the version another tab wrote. */
    public async save(draft: StoredProgramDraft, seen: DraftVersion | null): Promise<DraftSave> {
        const row = serialize_program_draft(draft);
        const version = { revision: row.revision, executing_tab_id: row.executing_tab_id };
        try {
            return await this.database.run(database => database.transaction('rw', database.program_drafts, async (): Promise<DraftSave> => {
                const stored = await database.program_drafts.get(row.draft_id);
                if (stored !== undefined && !is_expected(stored, seen, row.executing_tab_id)) {
                    const is_same = stored.text === row.text && stored.original === row.original && stored.base_etag === row.base_etag
                        && stored.path === row.path && stored.board_id === row.board_id;
                    if (is_same) return { kind: 'saved', version: { revision: stored.revision, executing_tab_id: stored.executing_tab_id } };
                    const draft_id = unique_id();
                    await database.program_drafts.add({ ...row, draft_id });
                    return { kind: 'branched', draft_id, version, other: stored };
                }
                await database.program_drafts.put(row);
                return { kind: 'saved', version };
            }));
        } catch (error: unknown) {
            console.warn(`program_drafts.ts:save, ${row.name} is only in this tab`, error);
            return { kind: 'failed' };
        }
    }

    /** Removes a document that nobody else has changed. */
    public async remove(draft_id: string, seen: DraftVersion | null, tab_id: string): Promise<'removed' | 'kept' | 'failed'> {
        try {
            return await this.database.run(database => database.transaction('rw', database.program_drafts, async () => {
                const stored = await database.program_drafts.get(draft_id);
                if (stored === undefined) return 'removed' as const;
                if (!is_expected(stored, seen, tab_id)) return 'kept' as const;
                await database.program_drafts.delete(draft_id);
                return 'removed' as const;
            }));
        } catch (error: unknown) {
            console.warn(`program_drafts.ts:remove, ${draft_id} is still stored`, error);
            return 'failed';
        }
    }
}
