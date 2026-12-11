// External
import { defineStore } from 'pinia';
import { computed, onScopeDispose, ref, shallowRef } from 'vue';

// Ours
import type { ServerSettingsView } from '@shared-types/generated';
import { use_autosave } from '../composables/use_autosave';
import { use_services } from '../services';
import type { SystemService } from '../services/SystemService';

type SettingsPatch = Parameters<SystemService['patch_server_settings']>[0];

/** Provides one server-authoritative settings readback and save state for the settings page. */
export const use_server_settings_store = defineStore('server_settings', () => {
    const { system } = use_services();
    const value = shallowRef<ServerSettingsView | null>(null);
    const error = ref<string | null>(null);
    let request: AbortController | null = null;
    const save = use_autosave<SettingsPatch>(async patch => {
        const reply = await system.patch_server_settings(patch);
        if (reply.is_ok) value.value = reply.value;
        else error.value = reply.error.message;
        return reply.is_ok;
    });
    const is_saving = computed(() => save.saving_state.value === 'pending' || save.saving_state.value === 'saving');

    /** Loads the effective values and their sources. */
    async function load(): Promise<void> {
        if (is_saving.value) return;
        request?.abort();
        const controller = new AbortController();
        request = controller;
        error.value = null;
        const reply = await system.server_settings(controller.signal);
        if (controller.signal.aborted) return;
        if (reply.is_ok) value.value = reply.value;
        else error.value = reply.error.message;
    }

    /** Saves one supported toggle and updates the form from the server's reply. */
    function update(patch: SettingsPatch): void {
        if (value.value === null || is_saving.value) return;
        request?.abort();
        error.value = null;
        save.queue(patch, 'toggle');
    }

    onScopeDispose(() => request?.abort());

    return { value, error, is_saving, load, update };
});
