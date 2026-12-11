// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';

// Ours
import ConsumablesPanel from '../components/ConsumablesPanel.vue';
import * as services from '../services';

describe('consumables panel', () => {
    it('should show use against the declared life and mark spent ones', () => {
        setActivePinia(createPinia());
        vi.spyOn(services, 'use_services').mockReturnValue({} as never);
        const wrapper = mount(ConsumablesPanel, {
            props: { rows: [
                { id: 'em', kind: 'cutter', used: 120, limit: 100, unit: 'mm3' },
                { id: 'laser', kind: 'laser_tube', used: 0.5, limit: null, unit: 'h' },
            ] },
        });
        expect(wrapper.get('[data-testid="consumable-em"]').text()).toContain('120.0 of 100.0 mm³ of aluminium');
        expect(wrapper.get('[data-testid="consumable-em"]').text()).toContain('Spent');
        expect(wrapper.get('[data-testid="consumable-laser"]').text()).toContain('0.500 h with the beam on');
        expect(wrapper.get('[data-testid="consumable-laser"]').text()).not.toContain('Spent');
    });
});
