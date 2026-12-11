// External
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';

// Ours
import type { WorkpieceSummary } from '@shared-types/generated';
import WorkpiecePanel from '../components/WorkpiecePanel.vue';

const summary = {
    id: 'stock', name: 'Stock', volume_mm3: 1, removed_mm3: 0, version: 1, epoch: 1, tile_count_allocated: 1,
    memory_bytes: 1, full_pitch_mm: 0.1, mode: 'optimized', materials_present: [], notes: [],
} as unknown as WorkpieceSummary;

describe('removing a cut-out piece', () => {
    it('should send the point once all three coordinates are entered', async () => {
        const wrapper = mount(WorkpiecePanel, {
            global: { plugins: [PrimeVue] },
            props: { summary, estimate: null, is_estimating: false, is_busy: false, problem: null,
                export_urls: { stl: null, sbwp: null, heightmap_png: null } },
        });
        const button = wrapper.get('[data-testid="wp-remove-body"]');
        expect(button.attributes('disabled')).toBeDefined();
        await wrapper.get('[data-testid="wp-seed-x"]').setValue('1.5');
        await wrapper.get('[data-testid="wp-seed-y"]').setValue('2');
        await wrapper.get('[data-testid="wp-seed-z"]').setValue('0.5');
        await button.trigger('click');
        expect(wrapper.emitted('remove_body')).toEqual([[[1.5, 2, 0.5]]]);
        wrapper.unmount();
    });
});
