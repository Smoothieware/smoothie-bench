// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';

// Ours
import MillingCard from '../components/configuration/overview/MillingCard.vue';
import { use_definition_editor_store } from '../stores/definition_editor';

describe('milling settings', () => {
    it('should write the whole table when the crash policy changes', async () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        const editor = use_definition_editor_store();
        const edit = vi.spyOn(editor, 'edit').mockImplementation(() => undefined as never);
        vi.spyOn(editor, 'is_editable', 'get').mockReturnValue(true);
        const wrapper = mount(MillingCard, { global: { plugins: [pinia] } });
        await wrapper.get('[data-testid="milling-pause"]').setValue(true);
        expect(edit).toHaveBeenCalledWith([{ op: 'set', path: '/milling', value: { crash_policy: 'pause' } }]);
        wrapper.unmount();
    });
});
