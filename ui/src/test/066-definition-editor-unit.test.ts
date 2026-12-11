// External
import 'fake-indexeddb/auto';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp, defineComponent, h, ref } from 'vue';

// Ours
import type { MachineDefinition, Suggestion } from '@shared-types/generated';
import { take_tab_id, use_definition_lock } from '../composables/use_definition_lock';
import { DexieEditorStorage, LOCK_STALE_MS } from '../persistence/editor_storage';
import type { DefinitionDraft, EditorStorage } from '../persistence/editor_storage';
import { ApiService } from '../services/ApiService';
import { DefinitionService } from '../services/DefinitionService';
import { DesignService } from '../services/DesignService';
import { services_key } from '../services';
import type { Services } from '../services';
import { CHECK_DELAY_MS, DRAFT_DELAY_MS, use_definition_editor_store } from '../stores/definition_editor';

/** SYNTHETIC definition with only what the guards and the editor read. */
function machine(): MachineDefinition {
    return {
        machine_id: 'mill', name: 'Mill', actuators: [], axes: [{ axis_id: 'x', max: 300 }],
        peripherals: [{ type: 'laser', peripheral_id: 'laser_main' }],
        tree: { root: 'base', links: [], joints: [] },
    } as unknown as MachineDefinition;
}

/** A fake server with one machine, and storage kept in memory. */
function fake() {
    const drafts = new Map<string, DefinitionDraft>();
    const state = {
        stored: machine(), revision: 1, checks: 0, aborted: 0, draft_advice_writes: 0, drafts,
        storage: {
            save_draft: (d: DefinitionDraft) => { drafts.set(d.machine_id, structuredClone(d)); return Promise.resolve(true); },
            load_draft: (id: string) => Promise.resolve(drafts.get(id) ?? null),
            delete_draft: (id: string) => { drafts.delete(id); return Promise.resolve(true); },
            acquire_lock: (lock: { tab_id: string }) => Promise.resolve(lock.tab_id),
            release_lock: () => Promise.resolve(),
        } satisfies EditorStorage,
        services: null as unknown as Services,
    };
    const answer = (status: number, body: unknown, etag?: number): Response => new Response(JSON.stringify(body), {
        status, headers: etag === undefined ? {} : { ETag: `"rev-${etag}"` },
    });
    const api = new ApiService({
        base_url: '', sleep: () => Promise.resolve(),
        fetch_impl: (url, init) => {
            init?.signal?.addEventListener('abort', () => { state.aborted += 1; });
            if (url.startsWith('/machines/validate')) {
                state.checks += 1;
                return Promise.resolve(answer(200, { errors: [], warnings: [], compatibility: null }));
            }
            if (init?.method === 'PUT') {
                const match = (init.headers as Record<string, string>)['If-Match'];
                const is_advice = url.endsWith('/design_advice');
                if (is_advice) state.draft_advice_writes += 1;
                if (match !== `"rev-${state.revision}"`) {
                    return Promise.resolve(answer(412, { code: 'stale_revision', message: 'saved since' }));
                }
                if (!is_advice) state.stored = JSON.parse(init.body as string) as MachineDefinition;
                state.revision += 1;
            }
            return Promise.resolve(answer(200, state.stored, state.revision));
        },
    });
    state.services = { api, definitions: new DefinitionService(api), design: new DesignService(api), editor_storage: state.storage } as unknown as Services;
    return state;
}

/** The editor store on the fake services. */
function editor_on(services: Services): ReturnType<typeof use_definition_editor_store> {
    const pinia = createPinia();
    const app = createApp({});
    app.provide(services_key, services);
    app.use(pinia);
    setActivePinia(pinia);
    return use_definition_editor_store();
}

const set_max = (value: number) => [{ op: 'set' as const, path: '/axes/0/max', value }];

describe('definition editor', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    it('should check once after rapid edits, keep a draft and undo to the saved value', async () => {
        const server = fake();
        const editor = editor_on(server.services);
        await editor.load('mill');
        expect([editor.editor_state, editor.revision, server.checks]).toEqual(['clean', 1, 1]);
        for (const value of [301, 302, 303]) editor.edit(set_max(value));
        expect([editor.editor_state, editor.is_report_current]).toEqual(['dirty', false]);
        await vi.advanceTimersByTimeAsync(Math.max(CHECK_DELAY_MS, DRAFT_DELAY_MS));
        expect([server.checks, editor.is_report_current]).toEqual([2, true]);
        expect(server.drafts.get('mill')?.definition.axes[0]?.max).toBe(303);
        expect(editor.dirty_members).toEqual(['axes']);
        editor.undo();
        expect([editor.value_at('/axes/0/max'), editor.editor_state, editor.can_redo]).toEqual([300, 'clean', true]);
        await vi.advanceTimersByTimeAsync(DRAFT_DELAY_MS);
        expect(server.drafts.size).toBe(0);
        editor.redo();
        expect(editor.value_at('/axes/0/max')).toBe(303);
    });

    it('should save over its revision and drop the draft', async () => {
        const server = fake();
        const editor = editor_on(server.services);
        await editor.load('mill');
        editor.edit(set_max(310));
        await vi.advanceTimersByTimeAsync(DRAFT_DELAY_MS);
        expect(await editor.save()).toBe(true);
        expect([editor.editor_state, editor.revision, server.drafts.size]).toEqual(['clean', 2, 0]);
    });

    it('should protect a dirty draft and adopt only revision-checked wizard acknowledgement writes', async () => {
        const server = fake();
        server.stored = { ...server.stored, design: {} as NonNullable<MachineDefinition['design']> };
        const editor = editor_on(server.services);
        const remove = { action: 'unforce', finding_id: 'WIZ_PULSE_RESOLUTION:axis:x' } as const;
        await editor.load('mill');
        editor.edit(set_max(310));
        expect(await editor.update_wizard_acknowledgement(remove)).toBe(false);
        expect(server.draft_advice_writes).toBe(0);
        expect(editor.value_at('/axes/0/max')).toBe(310);
        expect(await editor.save()).toBe(true);
        expect(await editor.update_wizard_acknowledgement(remove)).toBe(true);
        expect([editor.editor_state, editor.revision]).toEqual(['clean', 3]);
        server.stored = { ...server.stored, name: 'New name from another client' };
        server.revision = 4;
        expect(await editor.update_wizard_acknowledgement(remove)).toBe(false);
        expect([editor.editor_state, editor.revision, editor.is_dirty]).toEqual(['conflict', 3, false]);
        expect(await editor.resolve_conflict('keep_mine')).toBe(false);
        expect(await editor.resolve_conflict('take_server')).toBe(true);
        expect([editor.definition?.name, editor.editor_state, editor.revision]).toEqual(['New name from another client', 'clean', 4]);
    });

    it.each([['take_server', 400, 2], ['keep_mine', 310, 3]] as const)('should end a conflict with %s', async (choice, max, revision) => {
        const server = fake();
        const editor = editor_on(server.services);
        await editor.load('mill');
        editor.edit(set_max(310));
        server.stored = { ...machine(), axes: [{ axis_id: 'x', max: 400 }] } as unknown as MachineDefinition;
        server.revision = 2;
        expect(await editor.save()).toBe(false);
        expect(editor.editor_state).toBe('conflict');
        expect(editor.edit(set_max(1))).toBe(false);
        expect(await editor.resolve_conflict(choice)).toBe(true);
        expect([editor.value_at('/axes/0/max'), editor.revision, editor.editor_state]).toEqual([max, revision, 'clean']);
    });

    it('should offer a draft left by a closed tab and recover or drop it', async () => {
        const server = fake();
        const editor = editor_on(server.services);
        await editor.load('mill');
        editor.edit(set_max(350));
        await editor.close();
        await editor.load('mill');
        expect(editor.pending_draft?.definition.axes[0]?.max).toBe(350);
        expect(editor.edit(set_max(1))).toBe(false);
        editor.recover_draft();
        expect([editor.value_at('/axes/0/max'), editor.editor_state]).toEqual([350, 'dirty']);
        editor.undo();
        expect(editor.value_at('/axes/0/max')).toBe(300);
        editor.redo();
        await editor.close();
        await editor.load('mill');
        await editor.drop_draft();
        expect([server.drafts.size, editor.editor_state]).toEqual([0, 'clean']);
    });

    it('should show the machine before a slow storage answers, and keep its draft until offered', async () => {
        const server = fake();
        server.drafts.set('mill', { machine_id: 'mill', base_revision: 1, saved_at_ms: 0, definition: { ...machine(), name: 'Draft name' } });
        let answer = (): void => undefined;
        server.storage.load_draft = id => new Promise(resolve => { answer = () => resolve(server.drafts.get(id) ?? null); });
        const editor = editor_on(server.services);
        await editor.load('mill');
        expect(editor.editor_state).toBe('clean');
        editor.edit(set_max(301));
        await vi.advanceTimersByTimeAsync(DRAFT_DELAY_MS);
        expect(server.drafts.get('mill')?.definition.name).toBe('Draft name');
        answer();
        await vi.advanceTimersByTimeAsync(0);
        expect(editor.pending_draft?.definition.name).toBe('Draft name');
        await editor.drop_draft();
        await vi.advanceTimersByTimeAsync(DRAFT_DELAY_MS);
        expect(server.drafts.get('mill')?.definition.axes[0]?.max).toBe(301);
    });

    it('should apply a suggestion only to the copy that was checked', async () => {
        const server = fake();
        const editor = editor_on(server.services);
        await editor.load('mill');
        const removal: Suggestion = { type: 'remove_peripheral', id: 'laser_main' };
        editor.edit(set_max(310));
        expect(await editor.apply_suggestion(removal)).toBe('stale');
        expect(editor.value_at('/peripherals')).toHaveLength(1);
        expect(await editor.apply_suggestion(removal)).toBe('applied');
        expect(editor.value_at('/peripherals')).toHaveLength(0);
        editor.undo();
        expect(editor.value_at('/peripherals')).toHaveLength(1);
        await editor.check();
        const patched: Suggestion = { type: 'edit_definition', description: 'd', patch: { name: 'Renamed' } };
        expect(await editor.apply_suggestion(patched)).toBe('applied');
        expect([editor.value_at('/name'), editor.value_at('/axes/0/max')]).toEqual(['Renamed', 310]);
    });

    it('should keep the identity of a tab across a reload and give a duplicate its own', () => {
        sessionStorage.clear();
        const first = take_tab_id();
        expect(take_tab_id()).not.toBe(first);
        sessionStorage.setItem('definition_tab_id', first);
        expect([take_tab_id(), sessionStorage.getItem('definition_tab_id')]).toEqual([first, null]);
    });

    it('should not let a second tab discard the draft of the first', async () => {
        const server = fake();
        server.drafts.set('mill', { machine_id: 'mill', base_revision: 1, saved_at_ms: 0, definition: { ...machine(), name: 'n' } });
        const editor = editor_on(server.services);
        await editor.load('mill');
        editor.set_locked_elsewhere(true);
        await editor.drop_draft();
        expect(server.drafts.size).toBe(1);
    });

    it('should refuse edits while another tab holds the machine', async () => {
        const editor = editor_on(fake().services);
        await editor.load('mill');
        editor.set_locked_elsewhere(true);
        expect([editor.editor_state, editor.edit(set_max(1))]).toEqual(['locked_elsewhere', false]);
    });
});

describe('editor storage', () => {
    it('should give the lock to one tab until it is stale or released', async () => {
        const storage = new DexieEditorStorage('lock-test');
        const take = (tab_id: string, at: number) => storage.acquire_lock({ machine_id: 'mill', tab_id, refreshed_at_ms: at });
        expect(await take('a', 0)).toBe('a');
        expect(await take('b', LOCK_STALE_MS - 1)).toBe('a');
        expect(await take('b', LOCK_STALE_MS)).toBe('b');
        await storage.release_lock({ machine_id: 'mill', tab_id: 'a' });
        expect(await take('a', LOCK_STALE_MS + 1)).toBe('b');
        await storage.release_lock({ machine_id: 'mill', tab_id: 'b' });
        expect(await take('a', LOCK_STALE_MS + 2)).toBe('a');
    });

    it('should store a draft and read it back', async () => {
        const storage = new DexieEditorStorage('draft-test');
        const draft = { machine_id: 'mill', base_revision: 1, saved_at_ms: 5, definition: machine() };
        expect(await storage.save_draft(draft)).toBe(true);
        expect(await storage.load_draft('mill')).toEqual(draft);
        await storage.delete_draft('mill');
        expect(await storage.load_draft('mill')).toBeNull();
    });

    it('should hold the lock while the component lives and release it after', async () => {
        const server = fake();
        const released: string[] = [];
        server.storage.acquire_lock = () => Promise.resolve('other-tab');
        server.storage.release_lock = () => { released.push('released'); return Promise.resolve(); };
        const editor = editor_on(server.services);
        await editor.load('mill');
        const wrapper = mount(defineComponent({
            setup() { use_definition_lock(ref('mill'), 'me'); return () => h('div'); },
        }), { global: { provide: { [services_key as symbol]: server.services } } });
        await Promise.resolve();
        await Promise.resolve();
        expect(editor.editor_state).toBe('locked_elsewhere');
        wrapper.unmount();
        expect(released).toEqual(['released']);
    });
});
