// Plan 16 S16.7: the tool catalogue grid lists every tool family and the parameter form renders catalogue parameters.
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import type { CatalogueEntry } from '@shared-types/generated';
import ToolCatalogueGrid from '../components/wizard/steps/ToolCatalogueGrid.vue';
import ToolParameterForm from '../components/wizard/steps/ToolParameterForm.vue';

function entry(id: string, family: string, params: unknown[] = []): CatalogueEntry {
    return { id, family, name: id.toUpperCase(), summary: `about ${id}`, support: 'modelled', requires: [], requires_any_of: [], params, presets: [], category: 'tool' } as unknown as CatalogueEntry;
}

describe('tool catalogue grid', () => {
    it('groups by family and emits add with the entry id', async () => {
        const wrapper = mount(ToolCatalogueGrid, { props: { entries: [entry('a', 'laser'), entry('b', 'laser'), entry('c', 'fdm')], disabled: false } });
        expect(wrapper.findAll('h4').map(node => node.text())).toEqual(['laser', 'fdm']);
        await wrapper.findAll('button')[2]!.trigger('click');
        expect(wrapper.emitted('add')).toEqual([['c']]);
    });
    it('disables a tool that requires other parts', () => {
        const needy = { ...entry('n', 'changer'), requires_any_of: ['rack'] };
        const wrapper = mount(ToolCatalogueGrid, { props: { entries: [needy], disabled: false } });
        expect(wrapper.find('button').attributes('disabled')).toBeDefined();
        expect(wrapper.text()).toContain('Needs other parts');
    });
    it('disables adding while the wizard is busy', () => {
        const wrapper = mount(ToolCatalogueGrid, { props: { entries: [entry('a', 'laser')], disabled: true } });
        expect(wrapper.find('button').attributes('disabled')).toBeDefined();
    });
});

describe('tool parameter form', () => {
    const params = [
        { key: 'power_w', label: 'Power', unit: 'W', default: 5, min: 0, max: 50, integral: false, choices: [], detailed: false },
        { key: 'air', label: 'Air assist', unit: null, default: false, min: null, max: null, integral: false, choices: [], detailed: false },
        { key: 'lens', label: 'Lens', unit: null, default: 'f50', min: null, max: null, integral: false, choices: ['f50', 'f75'], detailed: false },
        { key: 'fine', label: 'Fine', unit: null, default: 1, min: null, max: null, integral: true, choices: [], detailed: true },
    ];
    const model = { tool_instance_id: 'x_1', catalogue_id: 'x', params: {}, mounting: { head: { head_id: 'h' } } };
    it('renders defaults, hides detailed fields and emits typed values', async () => {
        const wrapper = mount(ToolParameterForm, { props: { entry: entry('x', 'laser', params), model, disabled: false } as never });
        expect(wrapper.text()).toContain('Power (W)');
        expect(wrapper.text()).not.toContain('Fine');
        await wrapper.find('select').setValue('f75');
        await wrapper.findAll('input[type=checkbox]')[1]!.setValue(true);
        expect(wrapper.emitted('parameter')).toEqual([['lens', 'f75'], ['air', true]]);
    });
    it('applies a preset as one parameter event per override', async () => {
        const preset = { ...entry('x', 'laser', params), presets: [{ name: 'Small', values: { power_w: 2, air: true } }] };
        const wrapper = mount(ToolParameterForm, { props: { entry: preset, model, disabled: false } as never });
        await wrapper.find('[role=group] button').trigger('click');
        expect(wrapper.emitted('parameter')).toEqual([['power_w', 2], ['air', true]]);
    });
});
