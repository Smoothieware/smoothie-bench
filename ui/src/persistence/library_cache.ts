// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import type { MachineSummary } from '@shared-types/generated';
import { PageDatabase } from './cached_page';
import { is_machine_summary, is_record } from '../services/guards';

/** The last machine list the server sent. */
export interface LibraryCache {
    /** Replaces the cached list; false when browser storage is unavailable. */
    save(summaries: readonly MachineSummary[]): Promise<boolean>;
    /** The cached list, or null when there is none or it cannot be read. */
    load(): Promise<MachineSummary[] | null>;
}

/** One cached list. */
interface CachedList {
    list_id: string;
    items: unknown[];
}

/** Plain copy of one summary with every field listed (IndexedDB cannot store reactive proxies). */
export function serialize_summary(summary: MachineSummary): MachineSummary {
    return {
        id: summary.id,
        name: summary.name,
        kinematics: summary.kinematics,
        board_ids: [...summary.board_ids],
        family_tags: [...summary.family_tags],
        axis_count: summary.axis_count,
        revision: summary.revision,
        updated_at: summary.updated_at,
        template_of: summary.template_of,
        error: summary.error,
    };
}

/** The builder's browser database. */
class BuilderDatabase extends Dexie {
    public cached_lists!: Table<CachedList, string>;

    /** Declares the tables. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ cached_lists: 'list_id' });
    }
}

/** `LibraryCache` in IndexedDB. */
export class DexieLibraryCache implements LibraryCache {
    private readonly database: PageDatabase<BuilderDatabase>;

    /** Creates the cache; the database opens on first use. */
    public constructor(name = 'smoothie-bench-builder') {
        this.database = new PageDatabase(() => new BuilderDatabase(name));
    }

    /** Replaces the cached list. */
    public async save(summaries: readonly MachineSummary[]): Promise<boolean> {
        try {
            const row = { list_id: 'machines', items: summaries.map(serialize_summary) };
            await this.database.run(database => database.cached_lists.put(row));
            return true;
        } catch (error: unknown) {
            console.error('Error in library_cache.ts:save, cannot store the machine list', error);
            return false;
        }
    }

    /** Reads the cached list. */
    public async load(): Promise<MachineSummary[] | null> {
        try {
            const row: unknown = await this.database.run(database => database.cached_lists.get('machines'));
            if (!is_record(row) || !Array.isArray(row.items)) {
                return null;
            }
            return row.items.filter(is_machine_summary);
        } catch (error: unknown) {
            console.error('Error in library_cache.ts:load, cannot read the machine list', error);
            return null;
        }
    }
}
