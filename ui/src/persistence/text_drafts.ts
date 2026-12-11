// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import { is_record } from '../services/guards';
import { PageDatabase } from './cached_page';

/** Unsaved text of one board file, with the version it was edited from. */
export interface TextDraft {
    board_id: string;
    file: string;
    text: string;
    base_etag: string;
    saved_at_ms: number;
}

/** The browser's keeping of unsaved board file edits. Every operation survives unavailable storage. */
export interface TextDrafts {
    save(draft: TextDraft): Promise<void>;
    load(board_id: string, file: string): Promise<TextDraft | null>;
    remove(board_id: string, file: string): Promise<void>;
}

/** Whether a stored row is a draft. */
export function is_text_draft(value: unknown): value is TextDraft {
    return is_record(value) && typeof value.board_id === 'string' && typeof value.file === 'string'
        && typeof value.text === 'string' && typeof value.base_etag === 'string' && typeof value.saved_at_ms === 'number';
}

/** The browser database of board file drafts. */
class DraftDatabase extends Dexie {
    public text_drafts!: Table<TextDraft, [string, string]>;

    /** Declares the table. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ text_drafts: '[board_id+file]' });
    }
}

/** `TextDrafts` in IndexedDB. */
export class DexieTextDrafts implements TextDrafts {
    private readonly database: PageDatabase<DraftDatabase>;

    /** Creates the storage; the database opens on first use. */
    public constructor(name = 'smoothie-bench-text-drafts') {
        this.database = new PageDatabase(() => new DraftDatabase(name));
    }

    /** Keeps a draft. */
    public async save(draft: TextDraft): Promise<void> {
        try {
            await this.database.run(database => database.text_drafts.put({ ...draft }));
        } catch (error: unknown) {
            console.error(`Error in text_drafts.ts:save, ${draft.board_id}/${draft.file}`, error);
        }
    }

    /** The kept draft, or null. */
    public async load(board_id: string, file: string): Promise<TextDraft | null> {
        try {
            const row: unknown = await this.database.run(database => database.text_drafts.get([board_id, file]));
            return is_text_draft(row) ? row : null;
        } catch (error: unknown) {
            console.error(`Error in text_drafts.ts:load, ${board_id}/${file}`, error);
            return null;
        }
    }

    /** Forgets a draft. */
    public async remove(board_id: string, file: string): Promise<void> {
        try {
            await this.database.run(database => database.text_drafts.delete([board_id, file]));
        } catch (error: unknown) {
            console.error(`Error in text_drafts.ts:remove, ${board_id}/${file}`, error);
        }
    }
}
