// Plan 16 S16.8: head plate layout step, trim request and per-tool placement.
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';
import type { DesignPlateOutline, HeadDesign } from '@shared-types/generated';
import WizardLayoutStep from '../components/wizard/steps/WizardLayoutStep.vue';

/** SYNTHETIC head with a rectangular plate and two placed tools. */
function head(shape: HeadDesign['plate']['shape'] = { rectangle: { width: 60, depth: 40 } }): HeadDesign {
    return {
        head_id: 'head', plate: { shape, thickness_mm: 6, material: 'aluminium_6061', auto_trim: false },
        placements: [
            { tool_instance_id: 'spindle', position_mm: [-10, 20], rotation_deg: 0, side: 'front' },
            { tool_instance_id: 'probe_1', position_mm: [15, 12], rotation_deg: 0, side: 'front' },
        ],
        heights: [],
    } as unknown as HeadDesign;
}

const outline = (trimmed = false): DesignPlateOutline => ({
    head_id: 'head', perimeter_mm: [[-30, 0], [30, 0], [30, 40], [-30, 40]], hinge_window_mm: null, trimmed,
    footprints: [
        { tool_instance_id: 'spindle', polygons_mm: [[[-20, 10], [0, 10], [0, 30], [-20, 30]]] },
        { tool_instance_id: 'probe_1', polygons_mm: [[[10, 8], [20, 8], [20, 16], [10, 16]]] },
    ],
});

const tools = [{ id: 'spindle', name: 'Spindle' }, { id: 'probe_1', name: 'Probe' }];

function mount_step(props: Record<string, unknown> = {}) {
    return mount(WizardLayoutStep, {
        props: { head: head(), outline: outline(), tools, proposal: null, disabled: false, delta_required: false, ...props },
        global: { plugins: [PrimeVue] },
    });
}

describe('head plate layout step', () => {
    it('lists every tool with its position, not only the selected one', () => {
        const wrapper = mount_step();
        const rows = wrapper.findAll('[data-testid="placement-table"] tbody tr').map(row => row.findAll('th, td').map(cell => cell.text()));
        expect(rows).toEqual([['Spindle', '-10', '20'], ['Probe', '15', '12']]);
    });

    it('moves the tool chosen in the table with the number fields', async () => {
        const wrapper = mount_step();
        await wrapper.findAll('.head-layout__pick')[1]!.trigger('click');
        const inputs = wrapper.findAll('.head-layout__numbers input');
        const v = inputs.find(input => input.attributes('aria-label') === undefined && (input.element as HTMLInputElement).value === '12')!;
        (v.element as HTMLInputElement).value = '18';
        await v.trigger('change');
        await v.trigger('blur');
        const emitted = wrapper.emitted('placement') ?? [];
        expect(emitted.at(-1)).toEqual(['probe_1', [15, 18]]);
    });

    it('moves a focused footprint with the arrow keys, 1 mm or 5 mm with Shift, and ignores other keys', async () => {
        const wrapper = mount_step();
        const probe = wrapper.find('[data-tool="probe_1"]');
        await probe.trigger('keydown', { key: 'ArrowRight' });
        await probe.trigger('keydown', { key: 'ArrowUp', shiftKey: true });
        await probe.trigger('keydown', { key: 'a' });
        expect(wrapper.emitted('placement')).toEqual([['probe_1', [16, 12]], ['probe_1', [15, 17]]]);
        expect(probe.attributes('aria-label')).toContain('U 15 mm, V 12 mm');
    });

    it('does not move anything while disabled', async () => {
        const wrapper = mount_step({ disabled: true });
        await wrapper.find('[data-tool="spindle"]').trigger('keydown', { key: 'ArrowLeft' });
        expect(wrapper.emitted('placement')).toBeUndefined();
    });

    it('requests the trim and says honestly when the outline is still the full plate', async () => {
        const wrapper = mount_step();
        expect(wrapper.find('[data-testid="plate-trim-state"]').exists()).toBe(false);
        await wrapper.find('[data-testid="plate-trim"]').setValue(true);
        expect(wrapper.emitted('trim')).toEqual([[true]]);
        await wrapper.setProps({ trim: true } as never);
        expect(wrapper.get('[data-testid="plate-trim-state"]').text()).toContain('full plate');
        await wrapper.setProps({ outline: outline(true) } as never);
        expect(wrapper.get('[data-testid="plate-trim-state"]').text()).toContain('trimmed outline');
    });

    it('shows a triangular delta plate with its hinge boundary and centre mark', () => {
        const triangle = head({ delta_triangle: { side: 90 } });
        const wrapper = mount_step({
            head: triangle,
            outline: { ...outline(), perimeter_mm: [[-45, 0], [45, 0], [0, 78]], hinge_window_mm: [[-30, 5], [30, 5], [0, 55]] },
            delta_required: true,
        });
        expect(wrapper.find('.head-layout__hinges').exists()).toBe(true);
        expect(wrapper.find('.head-layout__centre').exists()).toBe(true);
        expect((wrapper.find('input[type="checkbox"]').element as HTMLInputElement).disabled).toBe(true);
        expect(wrapper.findAll('.head-layout__handle')).toHaveLength(1);
    });
});
