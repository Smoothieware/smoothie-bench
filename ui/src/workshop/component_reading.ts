// Ours
import type { MachineStateView } from '@shared-types/generated';
import type { StatusReport } from './status_report';

/** What a hit on a machine component resolves to. */
export type ComponentRef =
    | { kind: 'motor'; board_id: string; actuator: number; label: string; unit?: string }
    | { kind: 'axis'; axis_id: string; is_rotary: boolean }
    | { kind: 'heater'; peripheral_id: string; controller: string | null }
    | { kind: 'spindle'; peripheral_id: string }
    | { kind: 'sensor'; sensor_id: string; input_id?: string }
    | { kind: 'changer' };

/** One line of a label. `value` is null when unavailable; an authentic zero stays a number. */
export interface ReadingLine {
    name: string;
    value: string | null;
}

/** Discrepancy between the physical and the firmware position below which both are considered equal, mm. */
export const DISCREPANCY_MM = 0.01;

/** A number rendered with fixed decimals, or null when missing or not finite. Zero stays "0.00". */
export function format_number(value: number | null | undefined, decimals: number, unit: string): string | null {
    if (value === null || value === undefined || !Number.isFinite(value)) return null;
    return `${value.toFixed(decimals)}${unit === '' ? '' : ` ${unit}`}`;
}

/** Signed difference physical minus firmware, formatted with its sign. */
export function format_signed_error(physical: number, firmware: number, unit: string): string {
    const error = physical - firmware;
    return `${error >= 0 ? '+' : '−'}${Math.abs(error).toFixed(2)} ${unit}`;
}

/** Up to three labelled lines for a component, from the authoritative simulator state and the optional firmware report. */
export function component_lines(ref: ComponentRef, machine: MachineStateView | null, report: StatusReport | null): ReadingLine[] {
    if (machine === null) return [{ name: 'Reading', value: null }];
    switch (ref.kind) {
        case 'motor': {
            const actuator = machine.actuators.find(one => one.board_id === ref.board_id && one.actuator === ref.actuator);
            if (actuator === undefined) return [{ name: ref.label, value: null }];
            return [
                { name: `${ref.label} steps`, value: format_number(actuator.steps, 0, '') },
                { name: 'Forward / backward', value: `${actuator.forward_total} / ${actuator.backward_total}` },
                { name: 'Motor position', value: format_number(actuator.position, 2, ref.unit ?? 'mm') },
            ];
        }
        case 'axis': {
            const axis = machine.axes.find(one => one.axis_id === ref.axis_id);
            if (axis === undefined) return [{ name: ref.axis_id, value: null }];
            const unit = ref.is_rotary ? '°' : 'mm';
            const lines: ReadingLine[] = [
                { name: 'Physical', value: format_number(axis.position, 2, unit) },
                { name: 'Firmware', value: format_number(axis.firmware_position, 2, unit) },
            ];
            if (Math.abs(axis.position - axis.firmware_position) > DISCREPANCY_MM) lines.push({ name: 'Error (physical − firmware)', value: format_signed_error(axis.position, axis.firmware_position, unit) });
            return lines;
        }
        case 'heater': {
            const peripheral = machine.peripherals.find(one => one.peripheral_id === ref.peripheral_id);
            const controller = ref.controller === null ? undefined : report?.temperatures.find(one => one.name === ref.controller);
            const measured = peripheral?.heater ? peripheral.heater.actual_c : peripheral?.value;
            const actual = measured ?? controller?.current_c ?? null;
            const setpoint = peripheral?.heater ? peripheral.heater.target_c : parse_target(peripheral?.detail);
            const target = setpoint ?? controller?.target_c ?? null;
            return [
                { name: measured == null && controller ? 'Firmware temperature' : 'Temperature', value: format_number(actual, 1, '°C') },
                { name: setpoint == null && controller ? 'Firmware target' : 'Target', value: format_number(target, 1, '°C') },
                { name: 'Output', value: peripheral === undefined ? null : peripheral.is_on ? 'Heating' : 'Off' },
            ];
        }
        case 'spindle': {
            const peripheral = machine.peripherals.find(one => one.peripheral_id === ref.peripheral_id);
            if (peripheral === undefined) return [{ name: 'Spindle', value: null }];
            const spindle = peripheral.spindle ?? undefined;
            return [
                { name: 'Speed', value: format_number(peripheral.value, 0, 'rpm') },
                { name: 'Target', value: spindle === undefined ? null : format_number(spindle.target_rpm, 0, 'rpm') },
                { name: 'Cutting ready', value: spindle === undefined ? null : spindle.cutting_ready ? 'Yes' : 'No' },
            ];
        }
        case 'changer': return [
            { name: 'Selected tool', value: format_number(machine.tool.selected_tool_number, 0, '') },
            { name: 'Mounted tool', value: machine.tool.active_tool ?? null },
        ];
        case 'sensor': {
            const sensor = [...machine.endstops, ...machine.probes].find(one => one.id === ref.sensor_id);
            const input = machine.inputs.find(one => one.input_id === (ref.input_id ?? ref.sensor_id));
            if (sensor === undefined && input === undefined) return [{ name: ref.sensor_id, value: null }];
            // The simulated input and the firmware's acknowledgement are separate facts.
            return [
                { name: 'Input', value: sensor === undefined ? null : sensor.triggered ? 'Triggered' : 'Open' },
                { name: 'Firmware read', value: input?.firmware_read === null || input === undefined ? null : input.firmware_read ? 'Triggered' : 'Open' },
            ];
        }
    }
}

/** The numeric `target=` of a heater's detail string, when the simulator reports it. */
function parse_target(detail: string | undefined): number | null {
    const match = /target=(-?\d+(?:\.\d+)?)/.exec(detail ?? '');
    return match === null ? null : Number(match[1]);
}

/** Text of a label as one string for assistive technology. Unavailable values say so. */
export function describe_lines(lines: readonly ReadingLine[]): string {
    return lines.map(line => `${line.name}: ${line.value ?? 'Unavailable'}`).join(', ');
}
