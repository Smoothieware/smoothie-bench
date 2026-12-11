// Ours
import type { MachineDefinition, PeripheralDefinition, ValidationReport } from '@shared-types/generated';
import { section_of_path, section_of_subject } from '../section_registry';

/** One capability of a machine with how many of it there are. */
export interface Capability {
    label: string;
    count: number;
    detail: string;
    section_id: string;
}

/** One setup step: done, or not with a link to the section that completes it. */
export interface ChecklistItem {
    item_id: string;
    label: string;
    is_done: boolean;
    section_id: string;
}

const PROCESS_DEVICES: readonly PeripheralDefinition['type'][] = ['spindle', 'laser', 'extruder', 'gripper', 'feeder'];

/** What the working copy holds. */
export function capabilities_of(definition: MachineDefinition): Capability[] {
    const of_kind = (kind: PeripheralDefinition['type']) => definition.peripherals.filter(item => item.type === kind);
    const slots = of_kind('tool_changer').reduce((sum, item) => sum + ('slots' in item ? item.slots.length : 0), 0);
    const row = (label: string, names: string[], section_id: string, count = names.length): Capability =>
        ({ label, count, detail: names.join(', '), section_id });
    const device = (label: string, kind: PeripheralDefinition['type'], section_id: string) =>
        row(label, of_kind(kind).map(item => item.peripheral_id), section_id);
    return [
        row('Axes', definition.axes.map(axis => axis.axis_id), 'axes'),
        device('Spindles', 'spindle', 'spindles'),
        device('Extruders', 'extruder', 'extruders'),
        device('Lasers', 'laser', 'lasers'),
        row('Tool changer slots', of_kind('tool_changer').map(item => item.peripheral_id), 'tool-changer', slots),
        row('Probes', definition.probes.map(probe => probe.probe_id), 'probes'),
        row('Cameras', definition.cameras.map(camera => camera.id), 'cameras'),
    ];
}

/** The mandatory setup steps, from the definition and the findings of the last check. */
export function checklist_of(definition: MachineDefinition, report: ValidationReport | null, has_stock = false): ChecklistItem[] {
    const broken = new Set<string>();
    for (const finding of report?.errors ?? []) broken.add(section_of_path(finding.path, definition));
    for (const finding of report?.compatibility?.findings ?? []) {
        if (finding.severity === 'error' && !finding.acknowledged) broken.add(section_of_subject(finding.subject, definition));
    }
    const item = (item_id: string, label: string, section_id: string, is_present = true): ChecklistItem =>
        ({ item_id, label, section_id, is_done: report !== null && is_present && !broken.has(section_id) });
    const has_process = definition.peripherals.some(device => PROCESS_DEVICES.includes(device.type)) || definition.tools.length > 0;
    // A printer starts from an empty plate; every other machine works on stock.
    const tools = definition.peripherals.filter(device => PROCESS_DEVICES.includes(device.type));
    const is_printer = tools.length > 0 && tools.every(device => device.type === 'extruder');
    return [
        item('kinematics', 'Kinematics chosen and valid', 'kinematics'),
        item('axes', 'All required axes defined', 'axes', definition.axes.length > 0),
        item('process', 'At least one tool or process device', 'spindles', has_process),
        item('pins', 'Pin bindings complete and matching the board', 'board-config'),
        ...(is_printer ? [] : [item('stock', 'Stock created from this browser', 'stock', has_stock)]),
    ];
}
