// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import AxisTable from '../components/configuration/axes/AxisTable.vue';
import DeviceList from '../components/configuration/devices/DeviceList.vue';
import { services_key } from '../services';
import type { Services } from '../services';
import { use_definition_editor_store } from '../stores/definition_editor';

/** SYNTHETIC machine with `count` fans. */
function machine(count: number): MachineDefinition {
    return {
        axes: [], tools: [], probes: [], cameras: [], workholding: [],
        peripherals: Array.from({ length: count }, (_, index) => ({ type: 'fan', peripheral_id: `fan_${index}`, name: `Fan ${index}` })),
    } as unknown as MachineDefinition;
}

/** Milliseconds to mount the fan list of a machine. */
function mount_ms(count: number): number {
    const pinia = createPinia();
    setActivePinia(pinia);
    const services = { library: { schema: async () => ({ is_ok: false, error: { message: 'none' } }) } } as unknown as Services;
    const wrapper = mount(DeviceList, {
        props: { kind: 'fan', title: 'Fans', board_id: null },
        global: { plugins: [pinia, PrimeVue], provide: { [services_key as symbol]: services }, stubs: { FindingList: true } },
    });
    use_definition_editor_store().definition = machine(count);
    wrapper.unmount();
    const started = performance.now();
    const second = mount(DeviceList, {
        props: { kind: 'fan', title: 'Fans', board_id: null },
        global: { plugins: [pinia, PrimeVue], provide: { [services_key as symbol]: services }, stubs: { FindingList: true } },
    });
    const spent = performance.now() - started;
    expect(second.findAll('.device-card')).toHaveLength(count);
    second.unmount();
    return spent;
}

describe('builder performance', () => {
    it('mounts 50 devices in time proportional to a baseline of 5 in the same run', () => {
        mount_ms(5); // warm up
        const baseline = Math.max(...[1, 2, 3].map(() => mount_ms(5)));
        const large = Math.min(...[1, 2, 3].map(() => mount_ms(50)));
        // Ten times the cards; three times the proportional cost is the documented ceiling.
        expect(large).toBeLessThan(baseline * 30);
        // The gate is the ratio; the time limit only has to let a loaded host finish.
    }, 60_000);
});

/** Milliseconds to mount the axis table of a SYNTHETIC machine with `count` axes. */
function table_ms(count: number): number {
    const pinia = createPinia();
    setActivePinia(pinia);
    use_definition_editor_store().definition = {
        axes: Array.from({ length: count }, (_, index) => ({ axis_id: `a${index}`, kind: 'linear', min: 0, max: 1, max_speed: 1, endstops: [] })),
        actuators: [], endstops: [], inputs: [], tree: { joints: [], links: [] },
    } as unknown as MachineDefinition;
    const started = performance.now();
    const wrapper = mount(AxisTable, { global: { plugins: [pinia, PrimeVue] } });
    const spent = performance.now() - started;
    expect(wrapper.findAll('tbody tr')).toHaveLength(count);
    wrapper.unmount();
    return spent;
}

describe('axis table performance', () => {
    it('mounts 20 axes in time proportional to a baseline of 3 in the same run', () => {
        table_ms(3);
        const baseline = Math.max(...[1, 2, 3].map(() => table_ms(3)));
        expect(Math.min(...[1, 2, 3].map(() => table_ms(20)))).toBeLessThan(baseline * 20);
    }, 60_000);
});
