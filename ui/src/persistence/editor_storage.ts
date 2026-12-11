// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { PageDatabase } from './cached_page';
import { is_machine_definition, is_record } from '../services/guards';

/** A lock not refreshed for this long belongs to a tab that is gone. */
export const LOCK_STALE_MS = 20_000;

/** Unsaved edits of one machine. */
export interface DefinitionDraft {
    machine_id: string;
    /** Server revision the edits started from. */
    base_revision: number;
    saved_at_ms: number;
    definition: MachineDefinition;
}

/** Who may edit one machine. */
export interface DefinitionLock {
    machine_id: string;
    tab_id: string;
    refreshed_at_ms: number;
}

/** Browser storage of the builder. Failures are reported in the result: editing works without storage. */
export interface EditorStorage {
    save_draft(draft: DefinitionDraft): Promise<boolean>;
    load_draft(machine_id: string): Promise<DefinitionDraft | null>;
    delete_draft(machine_id: string): Promise<boolean>;
    /** Takes or refreshes the lock; answers the tab that holds it afterwards. */
    acquire_lock(lock: DefinitionLock): Promise<string>;
    release_lock(parameters: { machine_id: string; tab_id: string }): Promise<void>;
}

/** Plain copy of a draft with every field listed (IndexedDB cannot store reactive proxies). */
export function serialize_draft(draft: DefinitionDraft): DefinitionDraft {
    return {
        machine_id: draft.machine_id,
        base_revision: draft.base_revision,
        saved_at_ms: draft.saved_at_ms,
        // The definition is a JSON document from the server: its fields are the server's.
        definition: JSON.parse(JSON.stringify(draft.definition)) as MachineDefinition,
    };
}

/** A stored row that is still a draft. */
function is_draft(value: unknown): value is DefinitionDraft {
    return is_record(value) && typeof value.machine_id === 'string' && typeof value.base_revision === 'number'
        && typeof value.saved_at_ms === 'number' && is_machine_definition(value.definition);
}

/** The builder's editing tables. */
class EditorDatabase extends Dexie {
    public drafts!: Table<DefinitionDraft, string>;
    public locks!: Table<DefinitionLock, string>;

    /** Declares the tables. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ drafts: 'machine_id', locks: 'machine_id' });
    }
}

/** `EditorStorage` in IndexedDB. */
export class DexieEditorStorage implements EditorStorage {
    private readonly database: PageDatabase<EditorDatabase>;

    /** Creates the storage; the database opens on first use. */
    public constructor(name = 'smoothie-bench-editor') {
        this.database = new PageDatabase(() => new EditorDatabase(name));
    }

    /** Stores a draft. */
    public async save_draft(draft: DefinitionDraft): Promise<boolean> {
        try {
            const row = serialize_draft(draft);
            await this.database.run(database => database.drafts.put(row));
            return true;
        } catch (error: unknown) {
            console.error(`Error in editor_storage.ts:save_draft, ${draft.machine_id}`, error);
            return false;
        }
    }

    /** Reads a draft. */
    public async load_draft(machine_id: string): Promise<DefinitionDraft | null> {
        try {
            const row: unknown = await this.database.run(database => database.drafts.get(machine_id));
            return is_draft(row) ? row : null;
        } catch (error: unknown) {
            console.error(`Error in editor_storage.ts:load_draft, ${machine_id}`, error);
            return null;
        }
    }

    /** Drops a draft. */
    public async delete_draft(machine_id: string): Promise<boolean> {
        try {
            await this.database.run(database => database.drafts.delete(machine_id));
            return true;
        } catch (error: unknown) {
            console.error(`Error in editor_storage.ts:delete_draft, ${machine_id}`, error);
            return false;
        }
    }

    /** Takes the lock when it is free, ours or stale. Without storage every tab may edit. */
    public async acquire_lock(lock: DefinitionLock): Promise<string> {
        try {
            return await this.database.run(database => database.transaction('rw', database.locks, async () => {
                const held = await database.locks.get(lock.machine_id);
                const is_taken = held !== undefined && held.tab_id !== lock.tab_id
                    && lock.refreshed_at_ms - held.refreshed_at_ms < LOCK_STALE_MS;
                if (is_taken) {
                    return held.tab_id;
                }
                await database.locks.put({
                    machine_id: lock.machine_id, tab_id: lock.tab_id, refreshed_at_ms: lock.refreshed_at_ms,
                });
                return lock.tab_id;
            }));
        } catch (error: unknown) {
            console.error(`Error in editor_storage.ts:acquire_lock, ${lock.machine_id}`, error);
            return lock.tab_id;
        }
    }

    /** Frees the lock when this tab holds it. */
    public async release_lock(parameters: { machine_id: string; tab_id: string }): Promise<void> {
        try {
            await this.database.run(database => database.transaction('rw', database.locks, async () => {
                const held = await database.locks.get(parameters.machine_id);
                if (held?.tab_id === parameters.tab_id) {
                    await database.locks.delete(parameters.machine_id);
                }
            }));
        } catch (error: unknown) {
            console.error(`Error in editor_storage.ts:release_lock, ${parameters.machine_id}`, error);
        }
    }
}
