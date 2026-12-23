// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { PageDatabase } from './cached_page';
import { is_machine_definition, is_record } from '../services/guards';

/**
 * The last machine definitions the workshop drew, kept in the browser so a reopened workshop builds its machines from
 * them at once while the server's current copies are fetched (stale while revalidate). Never authoritative: the server
 * copy replaces a stored one as soon as it arrives, and a stored copy that fails the type guard is ignored.
 */
export interface MachineDefinitionStore {
    /** The stored definition and its exact JSON text, or null when there is none or storage is unavailable. */
    load(machine_id: string): Promise<{ definition: MachineDefinition; text: string } | null>;
    /** Every stored definition with its machine id (read in one go before the room is built); empty when storage is unavailable. */
    load_all(): Promise<StoredDefinitionRow[]>;
    /** Stores the JSON text of a definition; false when storage is unavailable. */
    save(machine_id: string, text: string): Promise<boolean>;
}

/** One stored definition as read back: its machine, the parsed definition and the exact JSON text. */
export interface StoredDefinitionRow { machine_id: string; definition: MachineDefinition; text: string }

/** One stored definition, as the JSON text the server sent (text keeps Vue proxies and functions out of IndexedDB). */
interface StoredDefinition {
    machine_id: string;
    text: string;
    saved_at: number;
}

/** The workshop's definition database. */
class DefinitionDatabase extends Dexie {
    public definitions!: Table<StoredDefinition, string>;

    /** Declares the tables. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ definitions: 'machine_id' });
    }
}

/** `MachineDefinitionStore` in IndexedDB. */
export class DexieMachineDefinitionStore implements MachineDefinitionStore {
    private readonly database: PageDatabase<DefinitionDatabase>;

    /** Creates the store; the database opens on first use. */
    public constructor(name = 'smoothie-bench-machine-definitions') {
        this.database = new PageDatabase(() => new DefinitionDatabase(name));
    }

    /** Reads one stored definition. */
    public async load(machine_id: string): Promise<{ definition: MachineDefinition; text: string } | null> {
        try {
            const row: unknown = await this.database.run(database => database.definitions.get(machine_id));
            if (!is_record(row) || typeof row.text !== 'string') return null;
            const definition: unknown = JSON.parse(row.text);
            return is_machine_definition(definition) ? { definition, text: row.text } : null;
        } catch (error: unknown) {
            console.error('Error in machine_definition_store.ts:load, cannot read a stored machine definition', error);
            return null;
        }
    }

    /** Reads every stored definition in one transaction, skipping rows that fail the type guard. */
    public async load_all(): Promise<StoredDefinitionRow[]> {
        try {
            const rows: unknown[] = await this.database.run(database => database.definitions.toArray());
            const found: StoredDefinitionRow[] = [];
            for (const row of rows) {
                if (!is_record(row) || typeof row.text !== 'string' || typeof row.machine_id !== 'string') continue;
                const definition: unknown = JSON.parse(row.text);
                if (is_machine_definition(definition)) found.push({ machine_id: row.machine_id, definition, text: row.text });
            }
            return found;
        } catch (error: unknown) {
            console.error('Error in machine_definition_store.ts:load_all, cannot read the stored machine definitions', error);
            return [];
        }
    }

    /** Replaces one stored definition. */
    public async save(machine_id: string, text: string): Promise<boolean> {
        try {
            const row: StoredDefinition = { machine_id, text, saved_at: Date.now() };
            await this.database.run(database => database.definitions.put(row));
            return true;
        } catch (error: unknown) {
            console.error('Error in machine_definition_store.ts:save, cannot store a machine definition', error);
            return false;
        }
    }
}
