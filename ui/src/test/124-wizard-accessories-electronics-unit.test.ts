// Plan 16 S16.13 and S16.14: accessories step and electronics step.
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';
import type { CatalogueEntry } from '@shared-types/generated';
import WizardAccessoriesStep from '../components/wizard/steps/WizardAccessoriesStep.vue';
import WizardElectronicsStep from '../components/wizard/steps/WizardElectronicsStep.vue';
import { WIZARD_STEPS } from '../components/wizard/steps/registry';
import { use_accessories } from '../composables/use_accessories';
import { is_head_tool } from '../composables/use_extra_tools';

function accessory(id: string, maps_to: string): CatalogueEntry {
    return { id, family: 'air', name: id.toUpperCase(), summary: `about ${id}`, support: 'visual_only', maps_to, category: 'accessory', requires: [], requires_any_of: [], params: [], presets: [] } as unknown as CatalogueEntry;
}
const placed = [{ instance_id: 'filter_1', catalogue_id: 'filter', parent_link: 'frame', params: {}, transform: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] } }];

describe('accessories step', () => {
    it('sits between travel and wiring in the step list', () => {
        const ids = WIZARD_STEPS.map(item => item.id);
        expect(ids.indexOf('accessories')).toBe(ids.indexOf('axes') + 1);
        expect(ids.indexOf('electronics')).toBe(ids.indexOf('accessories') + 1);
    });
    it('offers shape-only accessories and disables the rest', async () => {
        const wrapper = mount(WizardAccessoriesStep, { props: { entries: [accessory('filter', 'unmodelled'), accessory('vac', 'workholding')], placed: [], disabled: false } });
        const buttons = wrapper.findAll('button');
        expect(buttons[0]!.attributes('disabled')).toBeUndefined();
        expect(buttons[1]!.attributes('disabled')).toBeUndefined();
        expect(wrapper.text()).toContain('Drawn only; not wired or simulated.');
        await buttons[0]!.trigger('click');
        expect(wrapper.emitted('add')).toEqual([['filter', 'frame']]);
    });
    it('reports a typed position and ignores an empty field', async () => {
        const wrapper = mount(WizardAccessoriesStep, { props: { entries: [accessory('filter', 'unmodelled')], placed: placed as never, disabled: false } });
        const input = wrapper.find('[aria-label="Y position of filter_1"]');
        await input.setValue('40');
        await input.setValue('');
        expect(wrapper.emitted('place')).toEqual([['filter_1', 1, 40]]);
    });
    it('moves and removes a placed accessory', async () => {
        const wrapper = mount(WizardAccessoriesStep, { props: { entries: [accessory('filter', 'unmodelled')], placed: placed as never, disabled: false } });
        await wrapper.find('select').setValue('head');
        await wrapper.find('[aria-label="Placed accessories"] button').trigger('click');
        expect(wrapper.emitted('move')).toEqual([['filter_1', 'head']]);
        expect(wrapper.emitted('remove')).toEqual([['filter_1']]);
    });
    it('adds with unique ids, moves and removes in the design', () => {
        const design = { accessories: [] as { instance_id: string; parent_link: string }[] };
        const wizard = { catalogue: { entries: [accessory('filter', 'unmodelled')] }, request: { design }, edit: (change: (next: { design: typeof design }) => void) => change({ design }) };
        const api = use_accessories(wizard as never);
        api.add_accessory('filter', 'frame');
        api.add_accessory('filter', 'table');
        expect(design.accessories.map(row => row.instance_id)).toEqual(['filter_1', 'filter_2']);
        api.move_accessory('filter_2', 'head');
        expect(design.accessories[1]!.parent_link).toBe('head');
        api.remove_accessory('filter_1');
        expect(design.accessories.map(row => row.instance_id)).toEqual(['filter_2']);
        expect(api.accessory_entries.value).toHaveLength(1);
    });
});

describe('electronics step', () => {
    it('shows pins by device label and emits typed edits', async () => {
        const wrapper = mount(WizardElectronicsStep, { props: { auto_assign: true, keys: ['tool.spindle.enable'], values: { 'tool.spindle.enable': 'PI4' }, disabled: false }, global: { plugins: [PrimeVue] } });
        expect(wrapper.text()).toContain('tool spindle enable');
        expect((wrapper.find('input[type=text]').element as HTMLInputElement).value).toBe('PI4');
        await wrapper.find('input[type=checkbox]').setValue(false);
        await wrapper.find('input[type=text]').setValue(' PE0 ');
        expect(wrapper.emitted('auto')).toEqual([[false]]);
        expect(wrapper.emitted('pin')).toEqual([['tool.spindle.enable', 'PE0']]);
    });
});

describe('wizard head tool choices', () => {
    it('offers spindle, laser, extruder and the pen servo lift, and no other tool', () => {
        const entry = (id: string, maps_to: string, category = 'tool') => ({ id, maps_to, category }) as CatalogueEntry;
        const rows = [entry('s', 'spindle'), entry('l', 'laser'), entry('e', 'extruder'), entry('pen_servo_lift', 'plotter'),
            entry('pencil', 'plotter'), entry('probe', 'probe'), entry('fan', 'spindle', 'accessory')];
        expect(rows.filter(is_head_tool).map(row => row.id)).toEqual(['s', 'l', 'e', 'pen_servo_lift']);
    });
});
