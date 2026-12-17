// External
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import { use_boards_store } from '../stores/boards';

let calls = 0;
let mode: 'throw' | 'ok' = 'throw';

vi.mock('../services', () => ({
    use_services: () => ({
        boards: {
            act: async () => {
                calls += 1;
                if (mode === 'throw') throw new Error('network lost');
                return { is_ok: true, value: { definition: { board_id: 'b1', machine_id: 'm', name: '', ports: { redirects: [] } }, status: { state: 'running' }, urls: [], is_lan_exposed: false, session_id: null } };
            },
        },
        ws: { connect: () => undefined, subscribe: () => () => undefined },
    }),
}));

describe('a board action that fails mid-call', () => {
    beforeEach(() => { setActivePinia(createPinia()); calls = 0; mode = 'throw'; });
    it('releases the busy mark so the next action is sent', async () => {
        const store = use_boards_store();
        await store.act('b1', 'start').catch(() => undefined);
        expect(store.busy.b1).toBe(false);
        mode = 'ok';
        await store.act('b1', 'start');
        expect(calls).toBe(2);
    });
});
