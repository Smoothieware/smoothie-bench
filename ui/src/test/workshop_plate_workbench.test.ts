import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';

import PlateWorkbench from '../components/workshop/PlateWorkbench.vue';
import { DEFAULT_LOOK } from '../workshop/plate_style';

const saved = [{ id: 'style-1', name: 'Mine', panel_id: 'steel', stencil_id: 'type', pen_id: 'red' }];
const open = () => mount(PlateWorkbench, { props: { name: 'Bench 1', initial: DEFAULT_LOOK, saved } });

describe('plate workbench', () => {
    it('lists the blank panels and the saved styles in the pile', () => {
        const wrapper = open();
        expect(wrapper.findAll('[data-testid^=pile-blank]')).toHaveLength(6);
        expect(wrapper.find('[data-testid=pile-style-1]').exists()).toBe(true);
    });

    it('hangs back the written name; a blank panel keeps the chosen pen and stencil', async () => {
        const wrapper = open();
        await wrapper.get('[data-testid=plate-text]').setValue('Milling');
        await wrapper.get('[data-testid=pen-gold]').trigger('click');
        await wrapper.get('[data-testid=stencil-serif]').trigger('click');
        await wrapper.get('[data-testid="pile-blank:birch"]').trigger('click');
        await wrapper.get('[data-testid=plate-done]').trigger('click');
        expect(wrapper.emitted('commit')?.[0]).toEqual(['Milling', { panel_id: 'birch', stencil_id: 'serif', pen_id: 'gold' }]);
    });

    it('takes a saved style whole and keeps the name; Esc closes without committing', async () => {
        const wrapper = open();
        await wrapper.get('[data-testid=pile-style-1]').trigger('click');
        await wrapper.get('[data-testid=plate-done]').trigger('click');
        expect(wrapper.emitted('commit')?.[0]).toEqual(['Bench 1', { panel_id: 'steel', stencil_id: 'type', pen_id: 'red' }]);
        await wrapper.get('[data-testid=plate-workbench]').trigger('keydown.esc');
        expect(wrapper.emitted('close')).toHaveLength(1);
    });
});
