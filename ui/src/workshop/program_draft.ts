// Ours
import { unique_id } from '../format/unique_id';
import type { DraftSource, DraftVersion, StoredProgramDraft } from '../persistence/program_drafts';
import { editor_text, file_text } from './program_text';

/** Folder of the programs on a board's card. */
export const GCODE_DIR = 'gcode';

/** Owner id of documents that have no destination yet. */
export const UNASSIGNED = '';

/** Whether this browser keeps the current text: a timer being armed does not count as saved. */
export type LocalState = 'unchanged' | 'saving' | 'saved' | 'failed';

/** Why the card file may not be replaced by this document. */
export type DraftConflict = 'changed' | 'missing' | 'exists' | 'unverified';

/** One open program document: its own text and baseline, whatever is on the card now. */
export interface ProgramDraft {
    /** Identity inside this tab. */
    key: string;
    /** Identity of the recovery row. It changes when another tab took over the row. */
    draft_id: string;
    /** Destination board, or `UNASSIGNED`. */
    board_id: string;
    name: string;
    source: DraftSource;
    /** Exact text of the card file the edits started from, or null for a file that is not on the card. */
    original: string | null;
    /** Exact text of an imported file. */
    imported: string | null;
    /** Tag of the card file `original` was read with. */
    base_etag: string | null;
    conflict: DraftConflict | null;
    /** Editor text, LF only. */
    text: string;
    /** Counts every change of the text, the name and the destination. */
    revision: number;
    /** The recovery row this tab last read or wrote. */
    stored: DraftVersion | null;
    local: LocalState;
    /** When the recovery row was written. */
    saved_at_ms: number | null;
    /** Where the player was in the text, for this tab only. */
    caret: [number, number];
    scroll: number;
}

/** The exact text the document came from, or null for a new one. */
export function raw_text(draft: ProgramDraft): string | null {
    return draft.original ?? draft.imported;
}

/** A new or imported document is unsaved until it reaches the card, even before the first keystroke. */
export function is_dirty(draft: ProgramDraft): boolean {
    return draft.original === null || draft.text !== editor_text(draft.original);
}

/** The document exactly as Save writes it and Download hands it out. */
export function draft_content(draft: ProgramDraft): string {
    return file_text(draft.text, raw_text(draft));
}

/** Path of the document on its board's card. */
export function draft_path(draft: Pick<ProgramDraft, 'name'>): string {
    return `${GCODE_DIR}/${draft.name}`;
}

/** A document that has not been stored yet. */
export function create_draft(parameters: {
    board_id: string; name: string; source: DraftSource; original?: string | null; imported?: string | null; base_etag?: string | null;
}): ProgramDraft {
    const { board_id, name, source, original = null, imported = null, base_etag = null } = parameters;
    return {
        key: unique_id(), draft_id: unique_id(), board_id, name, source, original, imported, base_etag, conflict: null,
        text: editor_text(original ?? imported ?? ''), revision: 0, stored: null, local: 'unchanged', saved_at_ms: null, caret: [0, 0], scroll: 0,
    };
}

/** A document read back from the browser. Its baseline is unverified until the card has been compared. */
export function recover_draft(row: StoredProgramDraft): ProgramDraft {
    return {
        key: unique_id(), draft_id: row.draft_id, board_id: row.board_id, name: row.name, source: row.source, original: row.original,
        imported: row.imported, base_etag: row.base_etag, conflict: row.original === null ? null : 'unverified', text: row.text, revision: row.revision,
        stored: { revision: row.revision, executing_tab_id: row.executing_tab_id }, local: 'saved', saved_at_ms: row.saved_at_ms, caret: [0, 0], scroll: 0,
    };
}

/** The recovery row of a document. */
export function draft_row(draft: ProgramDraft, owner: { workshop_id: string; tab_id: string; now_ms: number }): StoredProgramDraft {
    return {
        schema: 1, draft_id: draft.draft_id, workshop_id: owner.workshop_id, board_id: draft.board_id, path: draft_path(draft), name: draft.name,
        source: draft.source, base_etag: draft.base_etag, original: draft.original, imported: draft.imported, text: draft.text,
        revision: draft.revision, saved_at_ms: owner.now_ms, executing_tab_id: owner.tab_id,
    };
}

const SOURCE_TEXT: Readonly<Record<DraftSource, string>> = {
    card: 'From the card', dropped: 'From your computer', sample: 'From an example', recovered: 'Recovered copy', new: 'New program',
};

/** Where the text came from, in words. */
export function source_label(draft: ProgramDraft): string {
    return SOURCE_TEXT[draft.source];
}

/** What this browser holds of the document, in words. It never claims anything about the card. */
export function local_label(draft: ProgramDraft): string {
    if (!is_dirty(draft)) return 'Same as the card file';
    return { unchanged: 'Not edited yet', saving: 'Saving locally', saved: 'Draft saved locally', failed: 'Only in this tab · Download a copy' }[draft.local];
}

/** The one problem that stands between this document and the card, in words. */
export function conflict_text(draft: ProgramDraft): string | null {
    switch (draft.conflict) {
        case 'changed': return 'Card changed since this draft.';
        case 'missing': return 'Card changed since this draft: the file is no longer there.';
        case 'exists': return `The card already has a file named ${draft.name}. Save this draft under another name.`;
        case 'unverified': return 'This draft has not been compared with the card yet.';
        default: return null;
    }
}
