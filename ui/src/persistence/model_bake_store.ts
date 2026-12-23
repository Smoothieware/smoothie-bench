// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import { PageDatabase } from './cached_page';
import { is_record } from '../services/guards';

/**
 * Pre-built 3D model data kept in the browser between visits (geometry as raw typed arrays, placements as plain
 * numbers), so a reopened workshop restores models instead of generating them again. A cache only: every entry is
 * checked against a fresh build in idle time after use and replaced when the model code changed, and an entry that
 * fails to read is ignored. No Three.js import here: the read starts from the app's first module, before the workshop
 * code has loaded; the workshop turns the data back into models.
 */
export interface ModelBakeStore {
    /** Every stored entry by key; empty when storage is unavailable. */
    load_all(): Promise<Map<string, unknown>>;
    /** Stores one entry (raw typed arrays stay binary); false when storage is unavailable. */
    save(key: string, data: unknown): Promise<boolean>;
}

/** One stored entry. */
interface StoredBake {
    key: string;
    data: unknown;
    saved_at: number;
}

/** Entries kept at most; the oldest go first (one room uses a few dozen; a stored model is about 0.1 MB on average, the pendant 0.9 MB). */
const MAX_ENTRIES = 120;

/** The bake database. */
class BakeDatabase extends Dexie {
    public bakes!: Table<StoredBake, string>;

    /** Declares the table. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ bakes: 'key, saved_at' });
    }
}

/** `ModelBakeStore` in IndexedDB. */
export class DexieModelBakeStore implements ModelBakeStore {
    private readonly database: PageDatabase<BakeDatabase>;

    /** Creates the store; the database opens on first use. */
    public constructor(name = 'smoothie-bench-model-bakes') {
        this.database = new PageDatabase(() => new BakeDatabase(name));
    }

    /** Reads every entry in one go. */
    public async load_all(): Promise<Map<string, unknown>> {
        const out = new Map<string, unknown>();
        try {
            const rows: unknown[] = await this.database.run(database => database.bakes.toArray());
            for (const row of rows) if (is_record(row) && typeof row.key === 'string') out.set(row.key, row.data);
        } catch (error) {
            console.error('Error in model_bake_store.ts:load_all, stored models were not read', error);
        }
        return out;
    }

    /** Writes one entry and trims the oldest beyond the limit. */
    public async save(key: string, data: unknown): Promise<boolean> {
        try {
            await this.database.run(async database => {
                await database.bakes.put({ key, data, saved_at: Date.now() });
                const extra = (await database.bakes.count()) - MAX_ENTRIES;
                if (extra > 0) await database.bakes.orderBy('saved_at').limit(extra).delete();
            });
            return true;
        } catch (error) {
            console.error('Error in model_bake_store.ts:save, a model was not stored', error);
            return false;
        }
    }
}
