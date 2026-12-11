// External
import 'fake-indexeddb/auto';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';

// Ours
import MachineStatusPanel from '../components/MachineStatusPanel.vue';
import PositionReadout from '../components/PositionReadout.vue';
import StatusStrip from '../components/StatusStrip.vue';
import WarningsList from '../components/WarningsList.vue';
import type { ConnectionState } from '../services/WebSocketService';
import type { WebSocketService } from '../services/WebSocketService';
import { sensor_lamps } from '../stores/machine';
import { use_warnings_store } from '../stores/warnings';
import { make_snapshot } from './fixtures';

describe('components', () => {
    it('PositionReadout should show one row per axis with homed flags and the tool tip', () => {
        const wrapper = mount(PositionReadout, {
            props: {
                rows: [
                    { axis_id: 'x', position: 10, firmware_position: 10, is_homed: true },
                    { axis_id: 'y', position: 20, firmware_position: 19.5, is_homed: false },
                ],
                tool_text: 'X 10.000 Y 0.000 Z -45.000',
                active_tool: 'endmill_6mm_2f',
                is_pose_valid: true,
            },
        });
        expect(wrapper.find('[data-testid="axis-x"]').text()).toContain('10.000');
        expect(wrapper.find('[data-testid="axis-x"]').text()).toContain('yes');
        expect(wrapper.find('[data-testid="axis-y"]').text()).toContain('19.500');
        expect(wrapper.find('[data-testid="axis-y"]').text()).toContain('no');
        expect(wrapper.find('[data-testid="tool-position"]').text()).toBe('X 10.000 Y 0.000 Z -45.000');
    });

    it('StatusStrip should show the state and emit pause, resume and reset', async () => {
        const props = {
            connection_state: 'open' as ConnectionState, session_state_text: 'running', snapshot_id: 42, sim_time_text: '00:00:01.000',
            playback_speed: 1, hold_causes: [] as string[], is_paused: false, can_command: true, can_step: false,
        };
        const wrapper = mount(StatusStrip, { props, global: { plugins: [PrimeVue] } });
        expect(wrapper.find('[data-testid="connection-state"]').text()).toContain('connected');
        expect(wrapper.find('[data-testid="snapshot-id"]').text()).toContain('42');
        await wrapper.find('[data-testid="pause"]').trigger('click');
        await wrapper.find('[data-testid="reset"]').trigger('click');
        const paused = mount(StatusStrip, { props: { ...props, is_paused: true }, global: { plugins: [PrimeVue] } });
        await paused.find('[data-testid="resume"]').trigger('click');
        expect(Object.keys(wrapper.emitted())).toEqual(expect.arrayContaining(['pause', 'reset']));
        expect(Object.keys(paused.emitted())).toContain('resume');
        const busy = mount(StatusStrip, { props: { ...props, is_paused: true, can_command: false }, global: { plugins: [PrimeVue] } });
        expect(busy.find('[data-testid="resume"]').attributes('disabled')).toBeDefined();
        expect(paused.find('[data-testid="step-events"]').exists()).toBe(false);
        expect(paused.get('[data-testid="step-time"]').attributes('disabled')).toBeDefined();
        const settled = mount(StatusStrip, {
            props: { ...props, is_paused: true, can_step: true, wall_to_sim_ratio: 0.5 }, global: { plugins: [PrimeVue] },
        });
        expect(settled.get('[data-testid="measured-speed"]').text()).not.toContain('limiting');
        await settled.get('[data-testid="step-time"]').trigger('click');
        await settled.get('[data-testid="step-10ms"]').trigger('click');
        await settled.get('[data-testid="step-1s"]').trigger('click');
        expect(settled.emitted('step')).toEqual([[{ sim_time_us: 100_000 }], [{ sim_time_us: 10_000 }], [{ sim_time_us: 1_000_000 }]]);
        const live_speed = settled.get('select[aria-label="Live speed"]');
        expect(live_speed.get('option[value="2"]').attributes('disabled')).toBeDefined();
        await live_speed.setValue('0.5');
        expect(settled.emitted('set_speed')).toEqual([[0.5]]);
        const replay = mount(StatusStrip, {
            props: { ...props, is_paused: true, is_replay: true, can_step: true }, global: { plugins: [PrimeVue] },
        });
        await replay.get('[data-testid="step-time"]').trigger('click');
        await replay.get('[data-testid="step-events"]').trigger('click');
        expect(replay.emitted('step')).toEqual([[{ sim_time_us: 100_000 }], [{ events: 1000 }]]);
        const slower = mount(StatusStrip, { props: { ...props, wall_to_sim_ratio: 0.75 }, global: { plugins: [PrimeVue] } });
        expect(slower.get('[data-testid="measured-speed"]').text()).toContain('0.75× · the bench is limiting speed');
    });

    it('MachineStatusPanel and WarningsList should render spindle, heater, lamps and warnings', async () => {
        const machine = make_snapshot().machine!;
        const panel = mount(MachineStatusPanel, {
            props: {
                spindles: machine.peripherals.filter(p => p.kind === 'spindle'),
                heaters: machine.peripherals.filter(p => p.kind === 'heater'),
                lamps: sensor_lamps(machine.endstops, machine.probes),
            },
        });
        expect(panel.find('[data-testid="spindle"]').text()).toContain('12 000 rpm');
        expect(panel.find('[data-testid="heater"]').text()).toContain('215.3 °C');
        expect(panel.find('[data-testid="lamp-x_min"]').attributes('data-triggered')).toBe('true');
        const pinia = createPinia();
        setActivePinia(pinia);
        const history = use_warnings_store();
        const ws = { subscribe: () => () => undefined } as unknown as WebSocketService;
        history.start(ws, 'component-warning-test');
        history.apply_snapshot(make_snapshot().warnings);
        const warnings = mount(WarningsList, {
            global: { plugins: [pinia] },
            props: { problem: { code: 'network_unreachable', message: 'down' }, can_seek: true, can_highlight: true, heading_id: 'chosen-warnings' },
        });
        expect(warnings.attributes('aria-labelledby')).toBe('chosen-warnings');
        expect(warnings.get('table').attributes('aria-labelledby')).toBe('chosen-warnings');
        expect(warnings.text()).toContain('machine.unhomed_motion');
        expect(warnings.text()).toContain('Board board0 · Axis y');
        expect(warnings.find('[data-testid="client-problem"]').text()).toContain('network_unreachable');
        await warnings.findAll('button').find(button => button.text() === 'Show in 3D')?.trigger('click');
        await warnings.get('button[aria-label^="Seek to"]').trigger('click');
        expect(warnings.emitted('highlight')).toEqual([[make_snapshot().warnings[0]]]);
        expect(warnings.emitted('seek')).toEqual([[0]]);
        warnings.unmount();
        history.stop();
    });
});
