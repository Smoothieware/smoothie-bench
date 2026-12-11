// Ours
import type { MachineDefinition, PeripheralDefinition, ToolKind } from '@shared-types/generated';
import type { DefinitionPatch } from '../../../stores/definition_patch';

/** The devices a head can carry, with the tools their mount accepts. */
const HEAD_TOOLS: Partial<Record<PeripheralDefinition['type'], ToolKind[]>> = {
    spindle: ['endmill', 'ball_endmill', 'bullnose_endmill', 'drill', 'v_bit', 'engraver', 'face_mill'],
    extruder: ['extruder'], laser: ['laser'], gripper: ['gripper', 'vacuum'],
};

/** Peripherals that can ride on a head. */
export function head_devices(definition: MachineDefinition): PeripheralDefinition[] {
    return definition.peripherals.filter(item => item.type in HEAD_TOOLS);
}

/** Names of the devices on a mount. */
export function devices_on(definition: MachineDefinition, mount_id: string): string[] {
    return head_devices(definition)
        .filter(item => 'tool_mount' in item && item.tool_mount === mount_id)
        .map(item => item.peripheral_id);
}

/** Edits adding a head on a link, with the chosen device moved onto it. */
export function add_head(definition: MachineDefinition, link_id: string, device_id: string | null): DefinitionPatch[] {
    const link = definition.tree.links.findIndex(item => item.link_id === link_id);
    if (link < 0) return [];
    const taken = new Set(definition.tools.map(item => item.mount_id));
    let number = 1;
    while (taken.has(`head_${number}`)) number += 1;
    const mount_id = `head_${number}`;
    const device = definition.peripherals.findIndex(item => item.peripheral_id === device_id);
    const kind = definition.peripherals[device]?.type;
    const tool_axis: [number, number, number] = [0, 0, -1];
    const offset = { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] };
    const attachment = { tool_mount: { mount_id, offset, tool_axis } };
    const patches: DefinitionPatch[] = [
        { op: 'add', path: '/tools/-', value: { mount_id, attached_to: link_id, accepts: (kind && HEAD_TOOLS[kind]) ?? [], default_tool: null, tool_axis, selected_when: null } },
        definition.tree.links[link]?.attachments
            ? { op: 'add', path: `/tree/links/${link}/attachments/-`, value: attachment }
            : { op: 'set', path: `/tree/links/${link}/attachments`, value: [attachment] },
    ];
    if (device >= 0) {
        patches.push({ op: 'set', path: `/peripherals/${device}/tool_mount`, value: mount_id });
        patches.push({ op: 'set', path: `/peripherals/${device}/attached_to`, value: link_id });
    }
    return patches;
}

/** Edits removing a head and its attachment point. Devices that named it are then reported by the check. */
export function remove_head(definition: MachineDefinition, index: number): DefinitionPatch[] {
    const mount_id = definition.tools[index]?.mount_id;
    if (mount_id === undefined) return [];
    const patches: DefinitionPatch[] = [{ op: 'remove', path: `/tools/${index}` }];
    definition.tree.links.forEach((link, at) => {
        const found = (link.attachments ?? []).findIndex(item => 'tool_mount' in item && item.tool_mount.mount_id === mount_id);
        if (found >= 0) patches.push({ op: 'remove', path: `/tree/links/${at}/attachments/${found}` });
    });
    return patches;
}
