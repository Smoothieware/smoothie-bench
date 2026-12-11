// External
import 'fake-indexeddb/auto';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import ToastService from 'primevue/toastservice';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp, reactive } from 'vue';
import { createMemoryHistory, createRouter } from 'vue-router';

// Ours
import type { MachineSummary, TemplateSummary } from '@shared-types/generated';
import DefinitionListPanel from '../components/configuration/DefinitionListPanel.vue';
import { DexieLibraryCache, serialize_summary } from '../persistence/library_cache';
import type { LibraryCache } from '../persistence/library_cache';
import { ApiService } from '../services/ApiService';
import { DefinitionService } from '../services/DefinitionService';
import { services_key } from '../services';
import type { Services } from '../services';
import { use_definition_library_store } from '../stores/definition_library';
import { local_time } from '../format/words';
import MachineSelector from '../components/shell/MachineSelector.vue';
import TemplatePickerDialog from '../components/configuration/TemplatePickerDialog.vue';
import { use_session_store } from '../stores/session';

/** SYNTHETIC template. */
const template: TemplateSummary = {
    template_id: 'mill_test', name: 'Test mill', description: 'A mill.', kinematics: 'linear_matrix',
    axes: ['x', 'y', 'z'], processes: ['milling', 'pick_and_place'], tags: [], is_user: false,
};

/** SYNTHETIC saved machine. */
function summary(id: string): MachineSummary {
    return {
        id, name: id.toUpperCase(), kinematics: 'linear_matrix', board_ids: ['board0'], family_tags: ['milling'],
        axis_count: 3, revision: 1, updated_at: '2026-11-26T10:00:00Z', template_of: null, error: null,
    };
}

/** A fake server holding a machine list. */
function fake_server(): { machines: MachineSummary[]; is_down: boolean; calls: string[]; services: Services; cache: LibraryCache } {
    let cached: MachineSummary[] | null = null;
    const state = {
        machines: [] as MachineSummary[], is_down: false, calls: [] as string[],
        cache: {
            save: (items: readonly MachineSummary[]) => { cached = items.map(serialize_summary); return Promise.resolve(true); },
            load: () => Promise.resolve(cached),
        } satisfies LibraryCache,
        services: null as unknown as Services,
    };
    const answer = (status: number, body: unknown): Response => new Response(status === 204 ? null : JSON.stringify(body), { status });
    const api = new ApiService({
        base_url: '/api/v1', sleep: () => Promise.resolve(),
        fetch_impl: (url, init) => {
            const method = init?.method ?? 'GET';
            const path = url.replace('/api/v1', '');
            state.calls.push(`${method} ${path}`);
            if (state.is_down) {
                return Promise.reject(new Error('refused'));
            }
            if (path === '/machines/templates') {
                return Promise.resolve(answer(200, { items: [template], next: null }));
            }
            if (method === 'GET' && path === '/machines') {
                return Promise.resolve(answer(200, { items: state.machines, next: null }));
            }
            if (method === 'DELETE') {
                state.machines = state.machines.filter(m => !path.endsWith(`/${m.id}`));
                return Promise.resolve(answer(204, null));
            }
            if (path === '/machines/from_template') {
                return Promise.resolve(answer(409, { code: 'id_taken', message: 'that id is taken' }));
            }
            return Promise.resolve(answer(404, {}));
        },
    });
    state.services = { api, definitions: new DefinitionService(api), library_cache: state.cache } as unknown as Services;
    return state;
}

/** A Pinia whose stores can inject the fake services. */
function activate_pinia(services: Services): ReturnType<typeof createPinia> {
    const pinia = createPinia();
    const app = createApp({});
    app.provide(services_key, services);
    app.use(pinia);
    setActivePinia(pinia);
    return pinia;
}

beforeEach(() => localStorage.clear());

describe('definition library store', () => {
    it('should load machines, keep the chosen one and delete it', async () => {
        const server = fake_server();
        server.machines = [summary('mill'), summary('printer')];
        activate_pinia(server.services);
        const library = use_definition_library_store();
        await library.refresh();
        expect(library.load_state).toBe('ready');
        expect(library.activate('nowhere')).toBe(false);
        expect(library.activate('printer')).toBe(true);
        expect(library.active_summary?.name).toBe('PRINTER');
        expect(await library.remove('printer')).toBe(true);
        expect(library.summaries.map(m => m.id)).toEqual(['mill']);
        expect(library.active_summary).toBeNull();
    });

    it('should show the cached list read-only when the server is down', async () => {
        const server = fake_server();
        server.machines = [summary('mill')];
        activate_pinia(server.services);
        const library = use_definition_library_store();
        await library.refresh();
        server.is_down = true;
        await library.refresh();
        expect([library.load_state, library.is_read_only, library.summaries.length]).toEqual(['offline', true, 1]);
        server.calls.length = 0;
        expect(await library.remove('mill')).toBe(false);
        expect(server.calls).toEqual([]);
    });

    it('should report a refused creation', async () => {
        const server = fake_server();
        activate_pinia(server.services);
        const library = use_definition_library_store();
        await library.refresh();
        expect(await library.create_from_template({ template_id: 'mill_test', name: 'Mill' })).toBeNull();
        expect(library.error_message).toBe('that id is taken');
        expect(library.is_busy).toBe(false);
    });
});

describe('library cache', () => {
    it('should store a reactive list in IndexedDB and read it back', async () => {
        const cache = new DexieLibraryCache('library-test');
        expect(await cache.load()).toBeNull();
        expect(await cache.save(reactive([summary('mill')]))).toBe(true);
        expect(await cache.load()).toEqual([summary('mill')]);
    });

    it('should list every summary field when serializing', () => {
        expect(Object.keys(serialize_summary(summary('a'))).sort()).toEqual(Object.keys(summary('a')).sort());
    });
});

describe('DefinitionListPanel', () => {
    it('should list machines and confirm before deleting', async () => {
        const server = fake_server();
        server.machines = [summary('mill')];
        const pinia = activate_pinia(server.services);
        const wrapper = mount(DefinitionListPanel, {
            attachTo: document.body,
            global: { plugins: [pinia, PrimeVue, ToastService], provide: { [services_key as symbol]: server.services } },
        });
        await use_definition_library_store().refresh();
        await flushPromises();
        expect(wrapper.text()).toContain('MILL');
        expect(wrapper.text()).toContain(local_time('2026-11-26T10:00:00Z'));
        await wrapper.find('[aria-label="Delete MILL"]').trigger('click');
        await flushPromises();
        expect(server.calls.some(c => c.startsWith('DELETE'))).toBe(false);
        document.querySelector<HTMLButtonElement>('[data-testid="confirm-delete"]')?.click();
        await flushPromises();
        expect(server.calls).toContain('DELETE /machines/mill');
        expect(wrapper.text()).toContain('No machine yet');
        wrapper.unmount();
    });
});

describe('template picker and selector', () => {
    it('should propose a name from the chosen template and ask the server to create it', async () => {
        const server = fake_server();
        const pinia = activate_pinia(server.services);
        await use_definition_library_store().refresh();
        const wrapper = mount(TemplatePickerDialog, {
            attachTo: document.body, props: { visible: true },
            global: { plugins: [pinia, PrimeVue, ToastService], provide: { [services_key as symbol]: server.services } },
        });
        await flushPromises();
        document.querySelector<HTMLButtonElement>('[data-testid="template-card"]')?.click();
        await flushPromises();
        expect(document.querySelector<HTMLInputElement>('[data-testid="template-name"]')?.value).toBe('Test mill');
        document.querySelector<HTMLFormElement>('[data-testid="template-picker"]')?.dispatchEvent(new Event('submit'));
        await flushPromises();
        expect(server.calls).toContain('POST /machines/from_template');
        expect(document.body.textContent).toContain('that id is taken');
        wrapper.unmount();
    });

    it('should retry a template picture that failed before showing the placeholder', async () => {
        vi.useFakeTimers();
        try {
            const server = fake_server();
            const pinia = activate_pinia(server.services);
            await use_definition_library_store().refresh();
            const wrapper = mount(TemplatePickerDialog, {
                attachTo: document.body, props: { visible: true },
                global: { plugins: [pinia, PrimeVue, ToastService], provide: { [services_key as symbol]: server.services } },
            });
            await flushPromises();
            const first = document.querySelector<HTMLImageElement>('[data-testid="template-card"] img');
            expect(first?.getAttribute('src') ?? '').not.toContain('attempt=');
            first?.dispatchEvent(new Event('error'));
            await vi.advanceTimersByTimeAsync(2000);
            await flushPromises();
            const retried = document.querySelector<HTMLImageElement>('[data-testid="template-card"] img');
            expect(retried?.getAttribute('src')).toContain('attempt=1');
            for (let i = 0; i < 6; i += 1) {
                document.querySelector<HTMLImageElement>('[data-testid="template-card"] img')?.dispatchEvent(new Event('error'));
                await vi.advanceTimersByTimeAsync(10000);
                await flushPromises();
            }
            expect(document.querySelector('[data-testid="template-card"] img')).toBeNull();
            wrapper.unmount();
        } finally {
            vi.useRealTimers();
        }
    });

    it('should lock editing selection during replay and let the simulation header switch sessions', async () => {
        const server = fake_server();
        server.machines = [summary('mill')];
        const pinia = activate_pinia(server.services);
        const router = createRouter({
            history: createMemoryHistory(),
            routes: [
                { path: '/configuration', name: 'configuration', component: { template: '<div />' } },
                { path: '/simulation/:session_id?', name: 'simulation', component: { template: '<div />' } },
            ],
        });
        await router.push({ name: 'configuration' });
        const wrapper = mount(MachineSelector, {
            global: { plugins: [pinia, PrimeVue, ToastService, router], provide: { [services_key as symbol]: server.services } },
        });
        await flushPromises();
        expect(wrapper.find('[data-p-disabled="true"], .p-disabled').exists()).toBe(false);
        const session = use_session_store();
        const replay = { id: 'recording-1', kind: 'replay', machine_id: 'mill' } as const;
        session.session = replay as never;
        session.sessions = [replay] as never;
        await flushPromises();
        expect(wrapper.find('[data-p-disabled="true"], .p-disabled').exists()).toBe(true);
        await router.push({ name: 'simulation', params: { session_id: replay.id } });
        await flushPromises();
        expect(wrapper.find('[data-p-disabled="true"], .p-disabled').exists()).toBe(false);
        expect(wrapper.text()).toContain('MILL (replay · recording-1)');
        wrapper.unmount();
    });
});
