// External
import 'fake-indexeddb/auto';
import Dexie from 'dexie';
import { createPinia, setActivePinia } from 'pinia';
import { effectScope, reactive } from 'vue';
import { afterEach, describe, expect, it, vi } from 'vitest';

// Ours
import { use_autosave } from '../composables/use_autosave';
import { display_unit } from '../format/units';
import { default_ui_preferences, DexieUiPreferences, read_work_light, save_work_light, serialize_ui_preferences } from '../persistence/ui_preferences';
import { use_dialog_host } from '../stores/dialog_host';

afterEach(() => vi.useRealTimers());

describe('UI preferences', () => {
    it('migrates the old work-light setting and keeps saved choices scoped', async () => {
        const key = JSON.stringify(['bench-a', 'mill', 'work_light']);
        const other = JSON.stringify(['bench-b', 'mill', 'work_light']);
        localStorage.setItem(key, 'true');
        try {
            expect(await read_work_light(key)).toBe(true);
            localStorage.removeItem(key);
            expect(await read_work_light(key)).toBe(true);
            expect(await read_work_light(other)).toBe(false);
            await save_work_light(key, false);
            localStorage.setItem(key, 'true');
            expect(await read_work_light(key)).toBe(false);
        } finally {
            localStorage.removeItem(key);
        }
    });

    it('migrates an old row and stores a reactive edit as a plain preferences record', async () => {
        const name = 'ui-preferences-migration-test';
        const legacy = new Dexie(name);
        legacy.version(1).stores({ ui_preferences: 'id' });
        await legacy.table('ui_preferences').put({ id: 'default', length_unit: 'inch', camera_refresh_fps: 999 });
        legacy.close();

        const storage = new DexieUiPreferences(name);
        const initial = await storage.load();
        expect(initial).toEqual({ ...default_ui_preferences(), length_unit: 'inch' });
        const edited = reactive({ ...default_ui_preferences(), ...initial, camera_refresh_fps: 5 as const });
        edited.shown_overlays.push('endstops');
        expect(Object.keys(serialize_ui_preferences(edited))).toEqual([
            'id', 'theme_variant', 'density', 'length_unit', 'feed_unit', 'temperature_unit', 'viewport_quality',
            'is_trail_enabled', 'is_auto_camera', 'trail_length_seconds', 'shown_overlays', 'tile_gpu_budget_mb', 'geomorph_ms',
            'is_resolution_map_shown', 'camera_refresh_fps', 'warnings_toast_min_severity', 'confirm_destructive',
            'developer_mode', 'selected_session_id', 'panel_widths', 'workshop_screen', 'updated_at_ms',
        ]);
        await storage.save(edited);
        expect(await new DexieUiPreferences(name).load()).toEqual(edited);
    });

    it('round-trips lengths, feed rates and temperatures without changing the saved units', () => {
        const preferences = { ...default_ui_preferences(), length_unit: 'inch', feed_unit: 'inch/min', temperature_unit: 'F' } as const;
        const length = display_unit('mm', preferences);
        expect(length.label).toBe('in');
        expect(length.canonical(length.display(109.1))).toBeCloseTo(109.1, 9);
        expect(display_unit('mm/s', preferences).display(25.4)).toBeCloseTo(60, 9);
        expect(display_unit('°C', preferences).canonical(212)).toBe(100);
    });
});

describe('autosave', () => {
    it('coalesces number edits, waits longer for editor text and flushes on unmount', async () => {
        vi.useFakeTimers();
        const save = vi.fn<(value: string) => Promise<boolean>>().mockResolvedValue(true);
        const scope = effectScope();
        const autosave = scope.run(() => use_autosave(save))!;
        autosave.queue('toggle', 'toggle');
        await autosave.flush();
        expect(save.mock.calls).toEqual([['toggle']]);

        autosave.queue('3', 'number');
        await vi.advanceTimersByTimeAsync(500);
        autosave.queue('30', 'number');
        await vi.advanceTimersByTimeAsync(599);
        expect(autosave.saving_state.value).toBe('pending');
        expect(save).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(1);
        expect(save).toHaveBeenLastCalledWith('30');
        expect(autosave.saving_state.value).toBe('saved');

        autosave.queue('config edit', 'large_editor');
        await vi.advanceTimersByTimeAsync(999);
        expect(save).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(1);
        expect(save).toHaveBeenLastCalledWith('config edit');
        autosave.queue('last edit', 'text');
        scope.stop();
        await autosave.flush();
        expect(save).toHaveBeenLastCalledWith('last edit');
    });

    it('serializes asynchronous writes and surfaces a refused save', async () => {
        let finish!: (saved: boolean) => void;
        const save = vi.fn<(value: string) => Promise<boolean>>()
            .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
            .mockResolvedValueOnce(false);
        const scope = effectScope();
        const autosave = scope.run(() => use_autosave(save))!;
        autosave.queue('first', 'toggle');
        await Promise.resolve();
        autosave.queue('skipped', 'toggle');
        autosave.queue('latest', 'toggle');
        expect(save.mock.calls).toEqual([['first']]);
        expect(autosave.saving_state.value).toBe('saving');
        finish(true);
        await autosave.flush();
        expect(save.mock.calls).toEqual([['first'], ['latest']]);
        expect(autosave.saving_state.value).toBe('error');
        scope.stop();
    });
});

describe('confirmation dialogs', () => {
    it('deduplicates requests, dismisses aborted callers, and ignores a stale answer', async () => {
        setActivePinia(createPinia());
        const host = use_dialog_host();
        const lifetime = new AbortController();
        const first_request = { title: 'First', message: 'First action', confirm_label: 'Continue', dedupe_key: 'first' };
        const first = host.request_confirmation(first_request, lifetime.signal);
        const duplicate = host.request_confirmation(first_request, lifetime.signal);
        const first_id = host.active!.id;
        const second = host.request_confirmation({ title: 'Second', message: 'Second action', confirm_label: 'Continue' });
        expect(host.active?.title).toBe('First');
        lifetime.abort();
        expect(await first).toBe(false);
        expect(await duplicate).toBe(false);
        host.resolve(first_id, true);
        expect(host.active?.title).toBe('Second');
        host.resolve(host.active!.id, true);
        expect(await second).toBe(true);
        expect(host.active).toBeNull();
    });
});
