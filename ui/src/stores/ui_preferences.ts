// External
import { defineStore } from 'pinia';
import { inject, ref, shallowRef } from 'vue';
import type { InjectionKey, Ref } from 'vue';

// Ours
import { use_autosave } from '../composables/use_autosave';
import type { SaveKind } from '../composables/use_autosave';
import { default_ui_preferences, DexieUiPreferences } from '../persistence/ui_preferences';
import type { UiPreferences } from '../persistence/ui_preferences';
import { read_preference } from '../services/local_preferences';

/** Presentational widgets can use defaults outside the application. */
export const ui_preferences_key: InjectionKey<Readonly<Ref<UiPreferences>>> = Symbol('ui_preferences');

/** Supplies presentation preferences only when running under the application shell. */
export function use_view_preferences(): Readonly<Ref<UiPreferences>> {
    return inject(ui_preferences_key, null) ?? shallowRef(default_ui_preferences());
}

/** UI settings are local to the browser and are applied immediately while writes settle in order. */
export const use_ui_preferences_store = defineStore('ui_preferences', () => {
    const storage = new DexieUiPreferences();
    const value = shallowRef(default_ui_preferences());
    const is_loaded = ref(false);
    const load_error = ref<string | null>(null);
    const autosave = use_autosave<UiPreferences>(async preferences => {
        await storage.save(preferences);
        return true;
    });
    let opening: Promise<void> | null = null;
    let pending_patch: Partial<UiPreferences> = {};

    /** Restores preferences and imports the prior per-view trail toggle on the first IndexedDB load. */
    function load(): Promise<void> {
        opening ??= read();
        return opening;
    }

    /** Merges edits already made during the initial read. */
    async function read(): Promise<void> {
        try {
            const stored = await storage.load();
            const old_trail = read_preference('simulation.show_trail', (entry): entry is boolean => typeof entry === 'boolean');
            value.value = {
                ...(stored ?? { ...default_ui_preferences(), is_trail_enabled: old_trail ?? true }),
                ...pending_patch,
            };
            if (Object.keys(pending_patch).length !== 0 || (stored === null && old_trail !== null)) {
                autosave.queue(value.value, 'toggle');
            }
        } catch {
            load_error.value = 'Browser preferences could not be loaded.';
        } finally {
            is_loaded.value = true;
            pending_patch = {};
        }
    }

    /** Applies a typed preference patch while preserving another edit made before storage opened. */
    function update(patch: Partial<UiPreferences>, kind: SaveKind = 'toggle'): void {
        value.value = { ...value.value, ...patch };
        if (is_loaded.value) autosave.queue(value.value, kind);
        else pending_patch = { ...pending_patch, ...patch };
    }

    return { read_workshop_view: storage.read_workshop_view.bind(storage), save_workshop_view: storage.save_workshop_view.bind(storage), read_machine_view: storage.read_machine_view.bind(storage), save_machine_view: storage.save_machine_view.bind(storage), value, is_loaded, load_error, saving_state: autosave.saving_state, load, update, flush: autosave.flush };
});
