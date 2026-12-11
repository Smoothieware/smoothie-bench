// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { describe, expect, it, vi } from 'vitest';

// Ours
import StockSection from '../components/configuration/sections/StockSection.vue';
import StockForm from '../components/StockForm.vue';
import { default_form, form_from_create, pitch_to_slider, slider_to_pitch, validate_form } from '../format/stock_form';
import { services_key } from '../services';
import { use_workpiece_store } from '../stores/workpiece';

describe('pitch slider', () => {
    it('is logarithmic between 0.02 and 1 mm and clamps finer pitches', () => {
        expect(slider_to_pitch(0)).toBe(0.02);
        expect(slider_to_pitch(100)).toBe(1);
        expect(slider_to_pitch(50)).toBeCloseTo(0.141, 3);
        expect(pitch_to_slider(0.01)).toBe(0);
        expect(slider_to_pitch(pitch_to_slider(0.1))).toBeCloseTo(0.1, 2);
    });
});

describe('remembered stock', () => {
    it('rebuilds the form that made a request', () => {
        const form = { ...default_form(), kind: 'cylinder' as const, diameter_mm: 30, pitch_mm: 0.05 };
        const create = validate_form(form).create;
        expect(create).not.toBeNull();
        if (create === null) return;
        expect(validate_form(form_from_create(create)).create).toEqual(create);
    });

    it('takes the suggested pitch when full resolution does not fit', async () => {
        const estimate = {
            cells: 1, rays_total: 1, full_resolution_bytes: 1, optimized_estimate_bytes: 1,
            fits_budget_full: false, warnings: [], suggested_pitch_mm: 0.2,
        };
        const wrapper = mount(StockForm, {
            props: { estimate, is_estimating: false, is_busy: false, problem: null }, global: { plugins: [PrimeVue] },
        });
        await wrapper.find('[data-testid="stock-use-suggested"]').trigger('click');
        await wrapper.find('form').trigger('submit');
        expect(wrapper.emitted('submit')?.[0]?.[0]).toMatchObject({ pitch_mm: 0.2 });
        wrapper.unmount();
    });
});

describe('stock section', () => {
    it('keeps the draft estimate when the session tracking restarts', () => {
        setActivePinia(createPinia());
        const store = use_workpiece_store();
        store.estimate = { cells: 7 } as never;
        store.stop();
        expect(store.estimate).toEqual({ cells: 7 });
    });

    it('resets the workpiece only after confirmation', async () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        const services = {
            ws: { connect: vi.fn(), disconnect: vi.fn(), on_state: () => () => undefined, connection_state: 'closed', subscribe: () => () => undefined },
            api: { list_sessions: () => Promise.resolve({ is_ok: true, value: { items: [] } }) },
        };
        const store = use_workpiece_store();
        store.summary = { id: 'wp', name: 'Block', full_pitch_mm: 0.1, removed_mm3: 5, volume_mm3: 10, origin_in_machine_mm: [0, 0, 0] } as never;
        const reset = vi.spyOn(store, 'reset').mockResolvedValue(true);
        const wrapper = mount(StockSection, {
            props: { label: 'Stock', icon: {}, section_id: 'stock' },
            global: {
                plugins: [pinia, PrimeVue], provide: { [services_key as symbol]: services },
                stubs: { StockForm: true, Dialog: { props: ['visible'], template: '<div v-if="visible"><slot /><slot name="footer" /></div>' } },
            },
        });
        await wrapper.find('[data-testid="stock-reset"]').trigger('click');
        expect(reset).not.toHaveBeenCalled();
        await wrapper.find('[data-testid="stock-reset-confirm"]').trigger('click');
        expect(reset).toHaveBeenCalledTimes(1);
        wrapper.unmount();
    });
});
