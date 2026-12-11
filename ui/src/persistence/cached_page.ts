// External
import type Dexie from 'dexie';

/** A storage operation unanswered for this long is treated as failed (opening one has been observed to take 25 s). */
export const STORAGE_TIMEOUT_MS = 30_000;

/**
 * A browser database handle that stays closed while the page sits in the back/forward cache. A frozen page cannot
 * finish an open or a transaction, and one left unfinished blocks the same database in the next page.
 */
export class PageDatabase<T extends Dexie> {
    private database: T | null = null;
    private is_page_cached = false;

    /** Creates the handle; `create` makes the database on first use. */
    public constructor(private readonly create: () => T) {
        if (typeof window === 'undefined') return;
        window.addEventListener('pagehide', event => {
            if (!event.persisted) return;
            this.is_page_cached = true;
            // Closing also stops Dexie from reopening for an operation that is still on its way.
            this.database?.close();
            this.database = null;
        });
        window.addEventListener('pageshow', () => {
            this.is_page_cached = false;
        });
    }

    /**
     * Runs one operation. It fails while the page is cached, and when the browser does not answer in time: a database
     * blocked by a frozen page never answers, and the builder must keep working without storage.
     */
    public async run<R>(operation: (database: T) => PromiseLike<R>): Promise<R> {
        const database = this.open();
        let timer: ReturnType<typeof setTimeout> | undefined;
        const limit = new Promise<never>((_resolve, reject) => {
            timer = setTimeout(() => reject(new Error('Browser storage did not answer')), STORAGE_TIMEOUT_MS);
        });
        try {
            return await Promise.race([operation(database), limit]);
        } finally {
            clearTimeout(timer);
        }
    }

    /** The database; throws while the page is cached. */
    private open(): T {
        if (this.is_page_cached) throw new Error('The page is leaving: browser storage is closed');
        this.database ??= this.create();
        return this.database;
    }
}
