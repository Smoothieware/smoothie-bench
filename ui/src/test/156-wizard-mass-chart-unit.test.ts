// External
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';

// Ours
import type { DesignChart } from '@shared-types/generated';
import WizardMassChart from '../components/wizard/WizardMassChart.vue';

/** Synthetic chart fixture: three parts of known mass moving with one axis. */
function chart(overrides: Partial<DesignChart> = {}): DesignChart {
    return {
        id: 'moving_mass_parts_z',
        label: 'Z moving mass by part; 2 more part(s) have no known mass',
        x_unit: 'part number',
        y_unit: 'kg',
        series: [[1, 4.7], [2, 1.2], [3, 0.05]],
        source: 'Synthetic fixture source.',
        operating_x: null,
        point_labels: ['Spindle', 'Z guide carriage blocks (4 × 0.300 kg)', 'Probe'],
        ...overrides,
    };
}

describe('WizardMassChart', () => {
    it('lists every part with its name, mass and a bar scaled to the heaviest part', () => {
        const wrapper = mount(WizardMassChart, { props: { chart: chart() } });
        const rows = wrapper.findAll('li');
        expect(rows).toHaveLength(3);
        expect(rows[0].text()).toContain('Spindle');
        expect(rows[0].text()).toContain('4.7 kg');
        expect(rows[1].text()).toContain('Z guide carriage blocks (4 × 0.300 kg)');
        const widths = rows.map(row => row.find('.mass-chart__bar > span').attributes('style'));
        expect(widths[0]).toContain('width: 100%');
        expect(widths[1]).toContain('width: 25.531');
        expect(widths[2]).toContain('width: 2%');
        expect(wrapper.text()).toContain('2 more part(s) have no known mass');
        expect(wrapper.text()).toContain('Synthetic fixture source.');
    });

    it('names the parts generically when the chart carries no labels and draws nothing for an empty series', () => {
        const unnamed = mount(WizardMassChart, { props: { chart: chart({ point_labels: [] }) } });
        expect(unnamed.findAll('li')[2].text()).toContain('Part 3');
        const empty = mount(WizardMassChart, { props: { chart: chart({ series: [], point_labels: [] }) } });
        expect(empty.find('figure').exists()).toBe(false);
    });
});
