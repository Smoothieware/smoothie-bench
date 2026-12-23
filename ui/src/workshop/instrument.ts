import type { MachineDefinition, LinkDefinition } from '@shared-types/generated';
import type { ComponentRef } from './component_reading';

/** Bind a visual to its configured source. Ambiguous channels stay unavailable. */
export function instrument(definition: MachineDefinition, link: LinkDefinition, tag: string): ComponentRef | null {
    const joint = definition.tree.joints.find(entry => entry.joint_id === link.parent_joint);
    const source = joint?.value_source;
    const axis_id = source && 'axis' in source ? source.axis.axis : joint?.joint_id;
    const axis = definition.axes.find(entry => entry.axis_id === axis_id);
    const name = tag.toLowerCase();
    if (/motor/.test(name)) {
        const index = /motor[:_](\d+)\b/.exec(name);
        const bindings = definition.actuators.filter(entry => index ? entry.actuator === Number(index[1])
            : 'motion' in entry.role && entry.role.motion.axis === axis_id);
        const motor = bindings.length === 1 ? bindings[0] : null;
        return motor ? { kind: 'motor', board_id: motor.board ?? '', actuator: motor.actuator, label: tag, unit: motor.unit === 'degree' ? '°' : 'mm' } : null;
    }
    const sensor = definition.endstops.find(entry => entry.endstop_id === tag);
    if (sensor) return { kind: 'sensor', sensor_id: sensor.endstop_id, input_id: sensor.input };
    const probe = definition.probes.find(entry => entry.probe_id === tag);
    if (probe) return { kind: 'sensor', sensor_id: probe.probe_id, input_id: probe.input };
    const sources = definition.peripherals.filter(entry => entry.peripheral_id === tag);
    const attached = definition.peripherals.filter(entry => (entry.type === 'heater' || entry.type === 'spindle') && entry.attached_to === link.link_id);
    const peripheral = sources[0] ?? (attached.length === 1 ? attached[0] : null);
    if (peripheral?.type === 'heater') return { kind: 'heater', peripheral_id: peripheral.peripheral_id, controller: peripheral.designator };
    if (peripheral?.type === 'spindle') return { kind: 'spindle', peripheral_id: peripheral.peripheral_id };
    if (peripheral?.type === 'tool_changer') return { kind: 'changer' };
    if (link.attachments.some(a => 'tool_mount' in a)) {
        const spindles = definition.peripherals.filter(entry => entry.type === 'spindle');
        if (spindles.length === 1) return { kind: 'spindle', peripheral_id: spindles[0]!.peripheral_id };
    }
    return axis ? { kind: 'axis', axis_id: axis.axis_id, is_rotary: axis.kind === 'rotary' } : null;
}
