// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';

// Ours
import PlotSheetCard from '../components/configuration/overview/PlotSheetCard.vue';
import { use_definition_editor_store } from '../stores/definition_editor';

describe('plotter sheet', () => {
    it('should add an A4 sheet when the sheet is made its own', async () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        const editor = use_definition_editor_store();
        const edit = vi.spyOn(editor, 'edit').mockImplementation(() => undefined as never);
        vi.spyOn(editor, 'is_editable', 'get').mockReturnValue(true);
        const wrapper = mount(PlotSheetCard, { global: { plugins: [pinia] } });
        await wrapper.get('[data-testid="sheet-own"]').setValue(true);
        expect(edit).toHaveBeenCalledWith([{ op: 'set', path: '/plot_sheet', value: { origin_mm: [0, 0], size_mm: [297, 210] } }]);
        wrapper.unmount();
    });
});
