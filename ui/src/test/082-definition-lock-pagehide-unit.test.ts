// External
import { mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';
import { defineComponent, ref } from 'vue';

// Ours
import { use_definition_lock } from '../composables/use_definition_lock';
import { services_key } from '../services';

/** Fires `pagehide` with the given back/forward cache flag. */
function hide(persisted: boolean): void {
    window.dispatchEvent(Object.assign(new Event('pagehide'), { persisted }));
}

describe('definition lock on page hide', () => {
    it('releases when the page goes away but starts no transaction for a cached page', () => {
        const storage = { acquire_lock: vi.fn().mockResolvedValue('tab'), release_lock: vi.fn().mockResolvedValue(undefined) };
        const wrapper = mount(defineComponent({
            setup() { use_definition_lock(ref('mill'), 'tab'); },
            template: '<div />',
        }), { global: { plugins: [createPinia()], provide: { [services_key as symbol]: { editor_storage: storage } } } });
        hide(true);
        expect(storage.release_lock).not.toHaveBeenCalled();
        hide(false);
        expect(storage.release_lock).toHaveBeenCalledWith({ machine_id: 'mill', tab_id: 'tab' });
        wrapper.unmount();
    });
});
