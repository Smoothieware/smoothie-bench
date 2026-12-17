// External
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import { use_workshop_store } from '../stores/workshop';

/** A promise the test settles by hand, so the order of replies is chosen. */
function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>(done => { resolve = done; });
    return { promise, resolve };
}

const state = (revision: number) => ({ is_ok: true, value: { revision, items: {}, orders: [] } });
const reads: Array<ReturnType<typeof deferred<unknown>>> = [];

vi.mock('../services', () => ({
    use_services: () => ({
        workshop: {
            get: () => { const d = deferred<unknown>(); reads.push(d); return d.promise; },
            catalogue: async () => ({ is_ok: true, value: { items: [] } }),
        },
    }),
}));

describe('Script C: an older reply never replaces a newer one', () => {
    beforeEach(() => { setActivePinia(createPinia()); reads.length = 0; });
    it('keeps revision 7 when the slower read of revision 5 answers last', async () => {
        const store = use_workshop_store();
        const first = store.load();
        const second = store.load();
        await Promise.resolve();
        reads[1]!.resolve(state(7));
        await second;
        reads[0]!.resolve(state(5));
        await first;
        expect((store.workshop as { revision: number }).revision).toBe(7);
    });
    it('an older read that is superseded does not return before the newer one has landed', async () => {
        const store = use_workshop_store();
        const first = store.load();
        const second = store.load();
        await Promise.resolve();
        reads[0]!.resolve(state(5));
        let first_done = false;
        void first.then(() => { first_done = true; });
        for (let i = 0; i < 10; i++) await Promise.resolve();
        expect(first_done).toBe(false);
        reads[1]!.resolve(state(7));
        await Promise.all([first, second]);
        expect((store.workshop as { revision: number }).revision).toBe(7);
    });
});
