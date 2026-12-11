// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import type { DesignRequest } from '@shared-types/generated';
import { is_design_request } from '../services/DesignService';
import { is_record } from '../services/guards';
import { PageDatabase } from './cached_page';

/** Unsaved answers scoped to their source file and server revision. */
export interface WizardDraft {
    id: string;
    revision: number | null;
    request: DesignRequest;
}

/** The wizard's draft table. */
class WizardDatabase extends Dexie {
    public drafts!: Table<WizardDraft, string>;

    /** Creates the database schema without changing the existing expert drafts. */
    public constructor() {
        super('smoothie-bench-wizard');
        this.version(1).stores({ drafts: 'id' });
    }
}

/** Browser draft persistence for new and existing designs. */
export class WizardDrafts {
    private readonly database = new PageDatabase(() => new WizardDatabase());

    /** Recovers answers based on the same saved definition. */
    public async load(id: string, revision: number | null): Promise<WizardDraft | null> {
        try {
            const row: unknown = await this.database.run(database => database.drafts.get(id));
            if (!is_record(row) || row.id !== id || row.revision !== revision || !is_design_request(row.request)) return null;
            return { id, revision, request: row.request };
        } catch (error: unknown) {
            console.error('Error in wizard_drafts.ts:load, cannot read wizard draft', error);
            return null;
        }
    }

    /** Serializes answers to a plain object for IndexedDB. */
    public async save(draft: WizardDraft): Promise<boolean> {
        try {
            const request: unknown = JSON.parse(JSON.stringify(draft.request));
            if (!is_design_request(request)) return false;
            await this.database.run(database => database.drafts.put({
                id: draft.id, revision: draft.revision, request,
            }));
            return true;
        } catch (error: unknown) {
            console.error('Error in wizard_drafts.ts:save, cannot save wizard draft', error);
            return false;
        }
    }

    /** Removes the saved machine's draft if it is still based on that revision. */
    public async remove(id: string, revision: number | null): Promise<void> {
        try {
            await this.database.run(database => database.transaction('rw', database.drafts, async () => {
                if ((await database.drafts.get(id))?.revision === revision) await database.drafts.delete(id);
            }));
        } catch (error: unknown) {
            console.error('Error in wizard_drafts.ts:remove, cannot remove wizard draft', error);
        }
    }
}
