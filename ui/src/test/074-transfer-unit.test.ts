// External
import { createPinia, setActivePinia } from 'pinia';
import { createApp } from 'vue';
import { describe, expect, it, vi } from 'vitest';

// Ours
import { services_key } from '../services';
import type { Services } from '../services';
import { ApiService } from '../services/ApiService';
import { TransferService } from '../services/TransferService';
import { use_machine_transfer_store } from '../stores/machine_transfer';

const preview = { machine_id: 'mill', name: 'Mill', exists: true, errors: [], warnings: [], carried: [] };

function setup(): { store: ReturnType<typeof use_machine_transfer_store>; calls: { url: string; init?: RequestInit }[] } {
    const calls: { url: string; init?: RequestInit }[] = [];
    const fetch_impl = vi.fn(async (url: string, init?: RequestInit) => {
        calls.push({ url, init });
        if (url.includes('/preview')) return Response.json(preview);
        if (url.includes('/machines/import')) return Response.json({ machine_id: 'mill', created: [], collisions: [{ kind: 'tool', id: 't1' }] }, { status: 201 });
        return Response.json({ items: [] });
    });
    const api = new ApiService({ base_url: '/api/v1', fetch_impl });
    const services = {
        api, transfer: new TransferService(api),
        definitions: { list: async () => ({ is_ok: true, value: { items: [] } }), list_templates: async () => ({ is_ok: true, value: { items: [] } }) },
        library_cache: { save: async () => undefined, load: async () => [] },
    } as unknown as Services;
    const pinia = createPinia();
    const app = createApp({});
    app.use(pinia);
    app.provide(services_key, services);
    setActivePinia(pinia);
    const store = app.runWithContext(() => use_machine_transfer_store());
    return { store, calls };
}

describe('machine import', () => {
    it('refuses a file type it cannot read without asking the server', async () => {
        const { store, calls } = setup();
        await store.choose(new File(['x'], 'part.stl'));
        expect(store.message).toContain('not supported');
        expect(calls).toHaveLength(0);
    });

    it('previews the file as a form, then replaces only when asked', async () => {
        const { store, calls } = setup();
        await store.choose(new File(['x'], 'mill.toml'));
        expect(store.preview?.exists).toBe(true);
        expect(calls[0]?.init?.body).toBeInstanceOf(FormData);
        expect(await store.confirm({ replace: true })).toBe(true);
        expect(calls[1]?.url).toBe('/api/v1/machines/import?replace=true');
        expect(store.message).toContain('Kept the existing tool t1');
    });
});
