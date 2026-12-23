import { describe, expect, it } from 'vitest';

import type { MachineStateView } from '@shared-types/generated';
import { component_lines, describe_lines, format_signed_error } from '../workshop/component_reading';

const machine = {
    axes: [{ axis_id: 'x', position: 150, firmware_position: 152.4, homed: true, min: 0, max: 300 }, { axis_id: 'a', position: 90, firmware_position: 90, homed: true, min: 0, max: 360 }],
    actuators: [{ board_id: 'b0', actuator: 0, steps: 12000, position: 150, forward_total: 12500, backward_total: 500 }],
    peripherals: [
        { peripheral_id: 'spindle', kind: 'spindle', is_on: false, value: 420, detail: '', spindle: { target_rpm: 0, clockwise: false, cutting_ready: false } },
        { peripheral_id: 'bed', kind: 'heater', is_on: false, value: 61, detail: 'target=60 level=0' },
        { peripheral_id: 'legacy', kind: 'spindle', is_on: true, value: 100, detail: '' },
    ],
    endstops: [{ id: 'xmin', triggered: true }], probes: [],
    inputs: [{ input_id: 'xmin', board_id: 'b0', pin: 1, active: true, level: true, firmware_read: null }],
} as unknown as MachineStateView;

describe('component readings', () => {
    it('shows the travel stop discrepancy as physical minus firmware', () => {
        const lines = component_lines({ kind: 'axis', axis_id: 'x', is_rotary: false }, machine, null);
        expect(lines.map(line => line.value)).toEqual(['150.00 mm', '152.40 mm', '−2.40 mm']);
        expect(format_signed_error(152.4, 150, 'mm')).toBe('+2.40 mm');
        expect(component_lines({ kind: 'axis', axis_id: 'a', is_rotary: true }, machine, null)).toHaveLength(2);
    });
    it('keeps a coasting spindle target at zero and never claims cutting readiness', () => {
        const lines = component_lines({ kind: 'spindle', peripheral_id: 'spindle' }, machine, null);
        expect(lines).toEqual([{ name: 'Speed', value: '420 rpm' }, { name: 'Target', value: '0 rpm' }, { name: 'Cutting ready', value: 'No' }]);
    });
    it('shows a legacy spindle target and readiness as unavailable', () => {
        const lines = component_lines({ kind: 'spindle', peripheral_id: 'legacy' }, machine, null);
        expect(lines.map(line => line.value)).toEqual(['100 rpm', null, null]);
        expect(describe_lines(lines)).toContain('Target: Unavailable');
    });
    it('keeps an unreported heater distinct from a measured zero', async () => {
        const { is_peripheral_view } = await import('../services/guards');
        const bed = { peripheral_id: 'bed', kind: 'heater', value: 0, is_on: false, detail: '', heater: { actual_c: null, target_c: 60 } };
        expect(is_peripheral_view(bed)).toBe(true);
        expect(is_peripheral_view({ ...bed, heater: {} })).toBe(false);
        expect(is_peripheral_view({ ...bed, heater: undefined })).toBe(true);
        const lines = component_lines({ kind: 'heater', peripheral_id: 'bed', controller: 'B' }, { ...machine, peripherals: [bed] }, null);
        expect(lines.map(line => line.value)).toEqual([null, '60.0 °C', 'Off']);
    });
    it('does not call an off heater cycle a fault, and falls back to the controller report', () => {
        const lines = component_lines({ kind: 'heater', peripheral_id: 'bed', controller: 'B' }, machine, null);
        expect(lines.map(line => line.value)).toEqual(['61.0 °C', '60.0 °C', 'Off']);
        const reported = component_lines({ kind: 'heater', peripheral_id: 'missing', controller: 'B' }, machine, { temperatures: [{ name: 'B', current_c: 22, target_c: 0 }] } as never);
        expect(reported[0]?.value).toBe('22.0 °C');
        expect(reported[1]?.value).toBe('0.0 °C');
    });
    it('shows motor totals by board and actuator and separates input from firmware read', () => {
        const motor = component_lines({ kind: 'motor', board_id: 'b0', actuator: 0, label: 'X motor' }, machine, null);
        expect(motor[1]?.value).toBe('12500 / 500');
        expect(component_lines({ kind: 'motor', board_id: 'b1', actuator: 0, label: 'X motor' }, machine, null)[0]?.value).toBeNull();
        expect(component_lines({ kind: 'sensor', sensor_id: 'xmin' }, machine, null).map(line => line.value)).toEqual(['Triggered', null]);
    });
    it('reports every line unavailable without a machine', () => {
        expect(component_lines({ kind: 'axis', axis_id: 'x', is_rotary: false }, null, null)).toEqual([{ name: 'Reading', value: null }]);
    });
});
