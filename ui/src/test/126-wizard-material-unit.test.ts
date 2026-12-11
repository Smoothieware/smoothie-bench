// Plan 16 S16.14: first workpiece step.
import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { DesignRequest, WorkpieceCreate } from '@shared-types/generated';
import WizardMaterialStep from '../components/wizard/steps/WizardMaterialStep.vue';
import { parts_csv, wiring_csv } from '../composables/use_design_exports';
import { WIZARD_STEPS } from '../components/wizard/steps/registry';

const cutter = (id: string, is_builtin: boolean, shank: number | null) => ({ is_builtin, used_by: [], tool: { id, name: id, shank_diameter_mm: shank } });
vi.mock('../services', () => ({ use_services: () => ({ workpieces: { estimate: vi.fn() }, library: { tools: async () => ({ is_ok: true,
    value: { items: [cutter('endmill', true, 3), cutter('mine', false, 3), cutter('probe', true, null)] } }) } }) }));

const saved: WorkpieceCreate = { id: 'wp_main', name: '', shape: { kind: 'box', size_mm: [10, 20, 5] }, origin_in_machine_mm: [0, 0, 0],
    material: 'aluminium_6061', pitch_mm: 0.1, resolution_mode: 'inherit', rotation_deg: [0, 0, 0] };

describe('wizard first workpiece step', () => {
    it('comes right before review', () => {
        expect(WIZARD_STEPS.at(-2)?.id).toBe('material');
    });

    it('stores a valid stock, shows it and removes it; file stock is refused', async () => {
        const wrapper = mount(WizardMaterialStep, { props: { model: saved, starting_tool: undefined }, global: { stubs: { StockForm: true } } });
        expect(wrapper.get('[data-testid="material-saved"]').text()).toContain('box of aluminium_6061');
        const form = wrapper.findComponent({ name: 'StockForm' });
        form.vm.$emit('submit', saved, null);
        form.vm.$emit('submit', saved, new File([], 'part.stl'));
        await wrapper.get('[data-testid="material-clear"]').trigger('click');
        expect(wrapper.emitted('save')).toEqual([[saved], [undefined]]);
        expect(wrapper.text()).toContain('cannot be saved with a design');
    });
});

describe('wizard starting tool and exports', () => {
    it('offers only built-in cutters and reports the choice', async () => {
        const wrapper = mount(WizardMaterialStep, { props: { model: undefined, starting_tool: undefined }, global: { stubs: { StockForm: true } } });
        await flushPromises();
        const select = wrapper.get('[data-testid="starting-tool"]');
        expect(select.findAll('option').map(option => option.attributes('value'))).toEqual(['', 'endmill']);
        await select.setValue('endmill');
        await select.setValue('');
        expect(wrapper.emitted('tool')).toEqual([['endmill'], [undefined]]);
    });

    it('writes wiring and parts as CSV with quoting', () => {
        expect(wiring_csv({ pin_assignments: { 'b.x': 'PE1', 'a,y': 'PE2' } })).toBe('signal,pin\n"a,y",PE2\nb.x,PE1\n');
        const choice = (catalogue_id: string) => ({ catalogue_id, params: {} });
        const text = parts_csv({ name: 'n', design: { architecture: choice('router'), tools: [], accessories: [],
            axes: [{ axis_group: 'x', drive: choice('belt'), guide: choice('rail'), motor: choice('nema'), motor_count: 2 }] } } as unknown as DesignRequest,
        id => id.toUpperCase());
        expect(text).toContain('frame,architecture,router,ROUTER,1');
        expect(text).toContain('axis,x motor,nema,NEMA,2');
    });
});
