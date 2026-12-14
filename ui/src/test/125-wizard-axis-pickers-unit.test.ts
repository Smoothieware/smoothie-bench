// Plan 16 S16.12: drive, guide, motor and endstop pickers of the axis step.
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import type { AxisDesign, CatalogueEntry } from '@shared-types/generated';
import WizardAxisPickers from '../components/wizard/steps/WizardAxisPickers.vue';
import { use_axis_choices } from '../composables/use_axis_choices';

function part(id: string, category: string): CatalogueEntry {
    return { id, category, name: id.toUpperCase(), family: 'f', summary: '', support: 'simulated', requires: [], requires_any_of: [], params: [], presets: [] } as unknown as CatalogueEntry;
}
function axis(group: string): AxisDesign {
    return { axis_group: group, drive: { catalogue_id: 'belt', params: { pitch: 2 } }, guide: { catalogue_id: 'rail', params: {} }, motor: { catalogue_id: 'nema17', params: {} },
        endstop_min: 'none', endstop_max: 'mechanical' } as unknown as AxisDesign;
}
const entries = [part('belt', 'drive'), part('screw', 'drive'), part('rail', 'guide'), part('nema17', 'motor'), part('nema23', 'motor')];

describe('axis pickers', () => {
    it('lists only the entries of each category and emits the chosen id', async () => {
        const wrapper = mount(WizardAxisPickers, { props: { axes: [axis('x')], entries, disabled: false } });
        const drive = wrapper.find('select[aria-label="Drive of axis x"]');
        expect(drive.findAll('option').map(node => node.text())).toEqual(['BELT', 'SCREW']);
        await drive.setValue('screw');
        await wrapper.find('select[aria-label="Maximum switch of axis x"]').setValue('optical');
        expect(wrapper.emitted('part')).toEqual([['x', 'drive', 'screw']]);
        expect(wrapper.emitted('endstop')).toEqual([['x', 'max', 'optical']]);
    });
    it('explains an empty design', () => {
        expect(mount(WizardAxisPickers, { props: { axes: [], entries, disabled: false } }).text()).toContain('once the design has axes');
    });
    it('replaces a part and resets its parameters only when the entry changes', () => {
        const design = { axes: [axis('x')] };
        const wizard = { edit: (change: (next: { design: typeof design }) => void) => change({ design }) };
        const { choose_part, choose_endstop } = use_axis_choices(wizard as never, () => []);
        choose_part('x', 'drive', 'belt');
        expect(design.axes[0]!.drive.params).toEqual({ pitch: 2 });
        choose_part('x', 'drive', 'screw');
        expect(design.axes[0]!.drive).toEqual({ catalogue_id: 'screw', params: {} });
        choose_endstop('x', 'min', 'inductive');
        expect(design.axes[0]!.endstop_min).toBe('inductive');
    });
    it('saves the generator default row the first time a part of an unsaved axis changes', () => {
        const design: { axes: AxisDesign[] } = { axes: [] };
        const wizard = { edit: (change: (next: { design: typeof design }) => void) => change({ design }) };
        const fallback = axis('y');
        const { choose_part } = use_axis_choices(wizard as never, () => [fallback]);
        choose_part('y', 'motor', 'nema23');
        expect(design.axes).toHaveLength(1);
        expect(design.axes[0]!.motor.catalogue_id).toBe('nema23');
        expect(design.axes[0]!.drive.catalogue_id).toBe('belt');
        expect(fallback.motor.catalogue_id).toBe('nema17');
    });
});
