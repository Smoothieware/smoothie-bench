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

const acts: Array<ReturnType<typeof deferred<unknown>>> = [];
const machine = { item_id: 'm1', catalogue_id: 'mill_desktop_3axis', name: 'Mill', kind: { machine: { board_ids: ['b1'] } }, location: { surface: { slot: 's', x_mm: 0, y_mm: 0, yaw_deg: 0, stacked_on: null } }, state: { powered: false } };

vi.mock('../services', () => ({
    use_services: () => ({
        workshop: {
            get: async () => ({ is_ok: true, value: { revision: 1, items: { m1: machine }, orders: [], slots: [] } }),
            catalogue: async () => ({ is_ok: true, value: { items: [] } }),
            apply: async () => ({ is_ok: true, value: { changed: [] } }),
        },
        boards: { list: async () => ({ is_ok: true, value: { items: [] } }), act: () => { const d = deferred<unknown>(); acts.push(d); return d.promise; } },
    }),
}));

describe('a newer power switch makes an older board reply stale', () => {
    beforeEach(() => { setActivePinia(createPinia()); acts.length = 0; });
    it('clears startup notes when switching off after fitting a missing tool', async () => {
        const store = use_workshop_store();
        await store.load();
        store.contents_notes = ['The pen holder is empty'];
        const shutdown = store.set_power('m1', false);
        await vi.waitFor(() => expect(acts.length).toBe(1));
        acts[0]!.resolve({ is_ok: true, value: { board_id: 'b1' } });
        await shutdown;
        expect(store.contents_notes).toEqual([]);
    });
    it('the older switch returns nothing, the newer one returns its board', async () => {
        const store = use_workshop_store();
        await store.load();
        const first = store.set_power('m1', true);
        await new Promise(done => setTimeout(done, 20));
        const second = store.set_power('m1', true);
        await new Promise(done => setTimeout(done, 20));
        expect(acts.length).toBe(2);
        acts[0]!.resolve({ is_ok: true, value: { board_id: 'b1', first: true } });
        acts[1]!.resolve({ is_ok: true, value: { board_id: 'b1', first: false } });
        expect(await first).toBeNull();
        expect(await second).toMatchObject({ first: false });
    });
});
