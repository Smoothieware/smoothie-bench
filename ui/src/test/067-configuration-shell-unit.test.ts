// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import ToastService from 'primevue/toastservice';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp } from 'vue';
import { createMemoryHistory, createRouter } from 'vue-router';

// Ours
import type { MachineDefinition, MachineSummary, ValidationReport } from '@shared-types/generated';
import DefinitionPreviewViewport from '../components/configuration/DefinitionPreviewViewport.vue';
import { PREVIEW_DELAY_MS, preview_sliders, preview_values } from '../components/configuration/preview_joints';
import { BUILDER_SECTIONS, section_badges, section_of_path } from '../components/configuration/section_registry';
import ConfigurationPage from '../pages/ConfigurationPage.vue';
import type { DefinitionDraft, EditorStorage } from '../persistence/editor_storage';
import { ApiService } from '../services/ApiService';
import { BoardConfigService } from '../services/BoardConfigService';
import { DefinitionService } from '../services/DefinitionService';
import { TransferService } from '../services/TransferService';
import { LibraryService } from '../services/LibraryService';
import { services_key } from '../services';
import type { Services } from '../services';
import { use_definition_editor_store } from '../stores/definition_editor';

/** SYNTHETIC definition: one sliding joint, one fixed joint, a laser and a heater. */
const machine = {
    machine_id: 'mill', name: 'Mill', actuators: [], axes: [], probes: [], tools: [], cameras: [], workholding: [], inputs: [], kinematics: { type: 'cartesian' },
    peripherals: [{ type: 'laser', peripheral_id: 'laser_main' }, { type: 'heater', peripheral_id: 'bed' }],
    tree: {
        root: 'base', links: [], joints: [
            { joint_id: 'x', parent_link: 'base', kind: 'prismatic', axis_in_parent: [1, 0, 0], limits: [-10, 300] },
            { joint_id: 'mount', parent_link: 'base', kind: 'fixed', axis_in_parent: [0, 0, 1], limits: null },
        ],
    },
} as unknown as MachineDefinition;

/** SYNTHETIC report with one finding per interesting place. */
const report = {
    errors: [{ code: 'DEF_E001', severity: 'error', path: '/axes/0/max', message: 'm', suggestion: null }],
    warnings: [{ code: 'DEF_W001', severity: 'warning', path: '/peripherals/1', message: 'm', suggestion: null }],
    compatibility: {
        machine_id: 'mill', boards: [], summary: { errors: 1, warnings: 1, infos: 0 },
        findings: [
            { finding_id: '1', code: 'CFG_E001', severity: 'error', subject: { kind: 'peripheral', id: 'laser_main' }, message: 'm', suggestions: [], acknowledged: false },
            { finding_id: '2', code: 'CFG_W001', severity: 'warning', subject: { kind: 'kinematics' }, message: 'm', suggestions: [], acknowledged: true },
        ],
    },
} as unknown as ValidationReport;

const summary: MachineSummary = {
    id: 'mill', name: 'Mill', kinematics: 'linear_matrix', board_ids: [], family_tags: [], axis_count: 1,
    revision: 1, updated_at: '2026-11-26T10:00:00Z', template_of: null, error: null,
};

/** Fake services for one stored machine. */
function fake_services(drafts = new Map<string, DefinitionDraft>()): Services {
    const storage: EditorStorage = {
        save_draft: d => { drafts.set(d.machine_id, d); return Promise.resolve(true); },
        load_draft: id => Promise.resolve(drafts.get(id) ?? null),
        delete_draft: id => { drafts.delete(id); return Promise.resolve(true); },
        acquire_lock: lock => Promise.resolve(lock.tab_id),
        release_lock: () => Promise.resolve(),
    };
    const api = new ApiService({
        base_url: '', sleep: () => Promise.resolve(),
        fetch_impl: url => {
            const body = url.startsWith('/machines/validate') ? report
                : url === '/machines/templates' ? { items: [], next: null }
                    : url === '/machines' ? { items: [summary], next: null } : machine;
            return Promise.resolve(new Response(JSON.stringify(body), { headers: { ETag: '"rev-1"' } }));
        },
    });
    return {
        api, ws: { connect: () => undefined, subscribe: () => () => undefined, on_state: () => () => undefined, connection_state: 'closed' }, definitions: new DefinitionService(api), library: new LibraryService(api), board_config: new BoardConfigService(api), transfer: new TransferService(api), editor_storage: storage,
        // The stock section asks for an estimate as soon as it mounts; none is available here.
        workpieces: { estimate: () => new Promise<never>(() => undefined) },
        library_cache: { save: () => Promise.resolve(true), load: () => Promise.resolve(null) },
    } as unknown as Services;
}

/** The configuration page at an address. */
async function open_page(path: string, services = fake_services()) {
    const router = createRouter({
        history: createMemoryHistory(),
        routes: [{ path: '/configuration/:section?', name: 'configuration', component: ConfigurationPage }],
    });
    const pinia = createPinia();
    const app = createApp({});
    app.provide(services_key, services);
    app.use(pinia);
    setActivePinia(pinia);
    await router.push(path);
    const wrapper = mount(ConfigurationPage, {
        global: {
            plugins: [pinia, PrimeVue, ToastService, router], provide: { [services_key as symbol]: services },
            stubs: { MachineCanvas: true },
        },
    });
    await flushPromises();
    await flushPromises();
    return { wrapper, router, editor: use_definition_editor_store() };
}

beforeEach(() => localStorage.clear());
afterEach(() => vi.useRealTimers());

describe('section registry', () => {
    it('should give every id, definition member and peripheral kind to one section', () => {
        for (const list of [
            BUILDER_SECTIONS.map(s => s.section_id), BUILDER_SECTIONS.flatMap(s => [...s.members]),
            BUILDER_SECTIONS.flatMap(s => [...s.peripherals]),
        ]) expect(new Set(list).size).toBe(list.length);
        expect(BUILDER_SECTIONS.flatMap(s => [...s.members])).toHaveLength(21);
        expect(BUILDER_SECTIONS.flatMap(s => [...s.peripherals])).toHaveLength(11);
        expect(section_of_path('/peripherals/1/max_c', machine)).toBe('heaters');
    });

    it('should count unacknowledged errors and warnings per section', () => {
        expect(Object.fromEntries(section_badges(report, machine))).toEqual({
            axes: { errors: 1, warnings: 0 }, heaters: { errors: 0, warnings: 1 }, lasers: { errors: 1, warnings: 0 },
        });
    });

    it('should offer sliders only for moving joints with limits, inside them', () => {
        expect(preview_sliders(machine, { x: 999 })).toEqual([{ joint_id: 'x', min: -10, max: 300, value: 300 }]);
    });

    it('keeps constant table translations while jogging the carriage', () => {
        const definition = structuredClone(machine);
        for (const value of [-150, -100, -90]) {
            definition.tree.joints.push({
                joint_id: String(value), parent_link: 'base', kind: 'prismatic',
                axis_in_parent: [1, 0, 0], limits: null, scale: 2, offset: 5, value_source: { constant: { value } },
            });
        }
        expect(preview_values(definition, preview_sliders(definition, { x: 12 }))).toEqual([12, 0, -295, -195, -175]);
    });
});

describe('configuration shell', () => {
    it.each([['/configuration', '/configuration/machines'], ['/configuration/nonsense', '/configuration/machines']])(
        'should send %s to %s when no machine is chosen', async (from, to) => {
            const { router } = await open_page(from);
            expect(router.currentRoute.value.path).toBe(to);
        });

    it('should open the chosen machine on the overview', async () => {
        const services = fake_services();
        const first = await open_page('/configuration/machines', services);
        await first.wrapper.find('[aria-label="Work on Mill"]').trigger('click');
        await flushPromises();
        await first.router.push('/configuration');
        await flushPromises();
        expect(first.router.currentRoute.value.path).toBe('/configuration/overview');
        expect(first.editor.definition?.machine_id).toBe('mill');
    });

    it('should show every section, its badges and the editor state, and react to shortcuts', async () => {
        const { wrapper, router, editor } = await open_page('/configuration/machines');
        await wrapper.find('[aria-label="Work on Mill"]').trigger('click');
        await flushPromises();
        for (const item of BUILDER_SECTIONS) {
            await router.push(`/configuration/${item.section_id}`);
            await flushPromises();
            expect(wrapper.find('.configuration__columns h2').text()).toContain(item.label);
        }
        expect(wrapper.find('[data-testid="nav-axes"] [aria-label="1 errors"]').exists()).toBe(true);
        expect(wrapper.find('[data-testid="compatibility-summary"]').text()).toContain('2 errors');
        expect(wrapper.find('[data-testid="editor-state"]').text()).toBe('Saved');
        await wrapper.find('[data-testid="machine-name"]').setValue('Renamed');
        expect(wrapper.find('[data-testid="editor-state"]').text()).toBe('Unsaved changes');
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true }));
        await flushPromises();
        expect(editor.definition?.name).toBe('Mill');
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'y', ctrlKey: true }));
        await flushPromises();
        expect(editor.definition?.name).toBe('Renamed');
        editor.set_locked_elsewhere(true);
        await flushPromises();
        expect(wrapper.find('[data-testid="editor-state"]').text()).toContain('Read-only');
        expect(wrapper.find('[data-testid="machine-name"]').attributes('disabled')).toBeDefined();
        wrapper.unmount();
    });

    it('shows the loaded revision and applies a newer saved revision while held', async () => {
        const services = fake_services();
        const session = {
            id: 'live_mill', machine_id: 'mill', kind: 'live', state: 'held', machine_revision: 0,
            board_ids: [], simulator: { process_id: 'sim_mill', pid: null, state: 'running' },
            links: { state: '', playback: '', ws: '' }, snapshot_id: 1,
        } as const;
        vi.spyOn(services.api, 'list_sessions').mockResolvedValue({
            is_ok: true, value: { items: [{ ...session, board_ids: [] }], next_cursor: null },
        });
        const reload = vi.spyOn(services.api, 'reload_definition').mockResolvedValue({
            is_ok: true, value: { session_id: session.id, command: 'reload_definition' },
        });
        vi.spyOn(services.api, 'get_session').mockResolvedValue({
            is_ok: true, value: { ...session, board_ids: [], machine_revision: 1 },
        });
        const { wrapper, router } = await open_page('/configuration/machines', services);
        await wrapper.find('[aria-label="Work on Mill"]').trigger('click');
        await router.push('/configuration/overview');
        await flushPromises();
        expect(wrapper.get('[data-testid="running-revision"]').text()).toContain('revision 0');
        await wrapper.get('[data-testid="reload-definition"]').trigger('click');
        await flushPromises();
        expect(reload).toHaveBeenCalledWith(session.id, expect.any(AbortSignal));
        expect(wrapper.get('[data-testid="running-revision"]').text()).toBe('Session uses revision 1.');
        expect(wrapper.find('[data-testid="reload-definition"]').exists()).toBe(false);
        wrapper.unmount();
    });

    it('should offer to recover a draft', async () => {
        // Dialogs teleport to the body; a leftover Recover button of another page must not take the click.
        document.body.innerHTML = '';
        const drafts = new Map<string, DefinitionDraft>([['mill', {
            machine_id: 'mill', base_revision: 1, saved_at_ms: 0, definition: { ...machine, name: 'Draft name' },
        }]]);
        const { wrapper, editor } = await open_page('/configuration/machines', fake_services(drafts));
        await wrapper.find('[aria-label="Work on Mill"]').trigger('click');
        await wrapper.vm.$router.push('/configuration/overview');
        // Page chunks load lazily, so a busy machine can need more than one flush before the offer is current.
        await vi.waitFor(() => {
            expect(editor.pending_draft).not.toBeNull();
        }, { timeout: 30_000 });
        await flushPromises();
        const button = document.body.querySelector<HTMLButtonElement>('[data-testid="recover-draft"]');
        expect(button, `editor state ${editor.editor_state}`).not.toBeNull();
        button?.click();
        await vi.waitFor(() => expect(editor.pending_draft).toBeNull(), { timeout: 30_000 });
        await flushPromises();
        expect(editor.definition?.name, `editor state ${editor.editor_state}, offer ${editor.pending_draft === null ? 'taken' : 'kept'}`).toBe('Draft name');
        wrapper.unmount();
    });

    it('should rebuild the preview only after the edits pause', async () => {
        const services = fake_services();
        const pinia = createPinia();
        const app = createApp({});
        app.provide(services_key, services);
        app.use(pinia);
        setActivePinia(pinia);
        const editor = use_definition_editor_store();
        await editor.load('mill');
        const wrapper = mount(DefinitionPreviewViewport, {
            global: { plugins: [pinia, PrimeVue], stubs: { MachineCanvas: true } },
        });
        const shown = () => (wrapper.findComponent({ name: 'MachineCanvas' }).props() as { definition: MachineDefinition }).definition.name;
        vi.useFakeTimers();
        editor.edit([{ op: 'set', path: '/name', value: 'Later' }]);
        await vi.advanceTimersByTimeAsync(PREVIEW_DELAY_MS - 1);
        expect(shown()).toBe('Mill');
        await vi.advanceTimersByTimeAsync(1);
        expect(shown()).toBe('Later');
        wrapper.unmount();
    });
});
