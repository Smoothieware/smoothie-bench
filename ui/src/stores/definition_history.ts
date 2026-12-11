// Ours
import type { DefinitionPatch } from './definition_patch';

/** Undo steps kept. */
export const HISTORY_LIMIT = 200;

/** Edits of one field closer together than this are one undo step. */
export const COALESCE_MS = 1000;

/** One undo step: the patches that reverse it, in the order to apply them. */
export interface HistoryEntry {
    inverses: DefinitionPatch[];
    /** The field of a single `set`, when later edits of it may join this step. */
    field: string | null;
    at_ms: number;
}

/** Undo and redo stacks. Values are never changed in place. */
export interface History {
    undo: readonly HistoryEntry[];
    redo: readonly HistoryEntry[];
}

/** No history. */
export const EMPTY_HISTORY: History = { undo: [], redo: [] };

/** Records a new edit, which discards the redo stack. */
export function record(history: History, entry: HistoryEntry): History {
    const last = history.undo.at(-1);
    const is_joined = last !== undefined && entry.field !== null && last.field === entry.field
        && entry.at_ms - last.at_ms < COALESCE_MS && history.redo.length === 0;
    // A joined step keeps the oldest inverse: undo returns to the value before the first keystroke.
    const undo = is_joined
        ? [...history.undo.slice(0, -1), { ...last, at_ms: entry.at_ms }]
        : [...history.undo, entry].slice(-HISTORY_LIMIT);
    return { undo, redo: [] };
}
