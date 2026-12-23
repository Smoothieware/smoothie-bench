// Ours
import type { MachineDefinition, MachineMount, ShopEntry } from '@shared-types/generated';
import { table_mirrored } from './table_axes';

const SETTER_ID = 'tool_setter';

/** Describe only the pocket contents confirmed by the workshop server. */
export function pocket_note({ definition, entry, number }: { definition: MachineDefinition; entry: ShopEntry; number: number }): string | null {
    const rack = definition.peripherals.find(peripheral => peripheral.type === 'tool_changer');
    const slot = rack?.slots[number - 1];
    if (!slot) return null;
    if (!slot.occupied) return `Rack slot ${number} is empty.`;
    if (!entry.sim_tool || entry.sim_tool !== slot.tool_id) return null;
    const mapped = rack?.selection?.numbers[slot.slot_id];
    const legacy = !rack?.selection && /^t[0-9]+$/i.test(slot.slot_id);
    const selection = mapped !== undefined ? ` (T${mapped})` : legacy ? ` (${slot.slot_id.toUpperCase()})` : '';
    return `${entry.name} is in rack slot ${number}${selection}.`;
}

/** Add or remove the tool setter and its contact geometry on the bed. */
export function tooling_change(definition: MachineDefinition, entry: ShopEntry, mount: MachineMount, host_size_mm: readonly [number, number, number], is_fitted: boolean): string | null {
    if (!entry.tags.includes(SETTER_ID)) return null;
    const table = definition.tree.links.find(link => link.attachments.some(one => 'workpiece_mount' in one));
    const holder = table?.attachments.find(one => 'workpiece_mount' in one);
    const input = definition.probes[0]?.input;
    if (table === undefined || holder === undefined || !('workpiece_mount' in holder) || input === undefined) return null;
    table.attachments = table.attachments.filter(one => !('probe_tip' in one && one.probe_tip.probe_id === SETTER_ID));
    definition.probes = definition.probes.filter(probe => probe.probe_id !== SETTER_ID);
    if (!is_fitted || typeof mount !== 'object' || !('work_area' in mount)) return 'The tool height sensor is off the machine.';
    // The bed's middle is the middle of the X and Y travel. Positions are machine coordinates; the marker hangs on the table.
    const mirrored = table_mirrored(definition);
    const on_axis = (axis_id: string, index: number, from_middle_mm: number): number => {
        const axis = definition.axes.find(one => one.axis_id === axis_id);
        if (axis === undefined) return 0;
        const offset = mirrored[index] ? -from_middle_mm : from_middle_mm;
        return Math.round(Math.min(axis.max, Math.max(axis.min, (axis.min + axis.max) / 2 + offset)));
    };
    const x = on_axis('x', 0, mount.work_area.x_mm - host_size_mm[0] / 2);
    const y = on_axis('y', 1, mount.work_area.y_mm - host_size_mm[1] / 2);
    // The sensor pose is the cylinder centre. The visible pad ends at the catalogue height.
    const pad_height = 4;
    // The synthetic fork holder has its collet face 30 mm above the nominal tip.
    const fork = definition.peripherals.some(device => device.type === 'tool_changer' && device.fork !== undefined);
    const z = (holder.workpiece_mount.offset.translation?.[2] ?? 0) + entry.size_mm[2] - pad_height / 2;
    const on_table = (value: number, index: number): number => (mirrored[index] ? -value : value);
    table.attachments.push({ probe_tip: { probe_id: SETTER_ID, offset: { translation: [on_table(x, 0), on_table(y, 1), z], rotation_euler_deg: [0, 0, 0] } } });
    definition.probes.push({
        probe_id: SETTER_ID, kind: 'tool_setter', input, tip: { cylinder: { radius: 8, height: pad_height } }, attached_to: SETTER_ID,
        ...(fork ? { tool_length_gauge_offset_mm: -30 } : {}),
        trigger_travel_mm: 0, deploy_pin: null, repeatability_mm: 0, overtravel_mm: 2, debounce_us: 0,
    });
    return `The tool height sensor stands at X ${x} Y ${y}, its top ${entry.size_mm[2]} mm above the table.`;
}
