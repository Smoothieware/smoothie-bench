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

const events: string[] = [];
const gates: Array<ReturnType<typeof deferred<unknown>>> = [];
const state = { is_ok: true, value: { revision: 1, items: {}, orders: [], slots: [] } };

vi.mock('../services', () => ({
    use_services: () => ({
        workshop: {
            get: async () => state,
            catalogue: async () => ({ is_ok: true, value: { items: [] } }),
            apply: async () => { events.push('apply start'); const gate = deferred<unknown>(); gates.push(gate); const response = await gate.promise;
                if (response) return response; events.push('apply end'); return { is_ok: true, value: { changed: [] } }; },
            undo: async () => { events.push('undo'); return { is_ok: true, value: {} }; },
            redo: async () => { events.push('redo'); return { is_ok: true, value: {} }; },
        },
        boards: { list: async () => ({ is_ok: true, value: { items: [] } }) },
    }),
}));

describe('undo and redo never overlap a command in flight', () => {
    beforeEach(() => { setActivePinia(createPinia()); events.length = 0; gates.length = 0; });
    it('reloads a lost response once without replaying the mutation', async () => {
        const store = use_workshop_store();
        const command = store.send([{ add_slot: { side: 'left', spec: null } }]);
        await new Promise(done => setTimeout(done, 0));
        gates[0]!.resolve({ is_ok: false, error: { code: 'network', message: 'Disconnected' } });
        expect((await command).is_ok).toBe(false);
        expect(store.workshop?.revision).toBe(1);
        expect(events).toEqual(['apply start']);
        expect(store.busy).toBe(false);
    });
    it('an undo asked while a command is being applied waits for it', async () => {
        const store = use_workshop_store();
        const command = store.send([{ add_slot: { side: 'left', spec: null } }]);
        await new Promise(done => setTimeout(done, 0));
        const undone = store.undo();
        await new Promise(done => setTimeout(done, 0));
        expect(events).toEqual(['apply start']);
        gates[0]!.resolve(undefined);
        await command;
        await undone;
        expect(events.indexOf('undo')).toBeGreaterThan(events.indexOf('apply end'));
    });
});
