// External
import 'fake-indexeddb/auto';
import type Dexie from 'dexie';
import { describe, expect, it, vi } from 'vitest';

// Ours
import { PageDatabase, STORAGE_TIMEOUT_MS } from '../persistence/cached_page';
import { DexieLibraryCache } from '../persistence/library_cache';

/** Fires a page transition event with the given back/forward cache flag. */
function transition(type: 'pagehide' | 'pageshow', persisted: boolean): void {
    window.dispatchEvent(Object.assign(new Event(type), { persisted }));
}

describe('browser storage of a page in the back/forward cache', () => {
    it('stays closed until the page is shown again', async () => {
        const logged = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        const cache = new DexieLibraryCache('cached-page-test');
        expect(await cache.save([])).toBe(true);
        transition('pagehide', true);
        expect(await cache.save([])).toBe(false);
        transition('pageshow', true);
        expect(await cache.load()).toEqual([]);
        logged.mockRestore();
    });

    it('fails an operation the browser never answers', async () => {
        vi.useFakeTimers();
        const handle = new PageDatabase(() => ({}) as Dexie);
        const outcome = expect(handle.run(() => new Promise<void>(() => undefined))).rejects.toThrow('did not answer');
        await vi.advanceTimersByTimeAsync(STORAGE_TIMEOUT_MS);
        await outcome;
        vi.useRealTimers();
    });
});
