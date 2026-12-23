import type { MachineDefinition } from '@shared-types/generated';

/**
 * Which of X, Y and Z move the table: a machine coordinate runs the other way on the table along such an axis, so
 * the spot at machine Y = 285 sits at Y = -285 on a table that moves in Y.
 */
export function table_mirrored(definition: Pick<MachineDefinition, 'tree'>): [boolean, boolean, boolean] {
    const table = definition.tree.links.find(link => link.attachments.some(attachment => 'workpiece_mount' in attachment));
    return carrier_mirrored(definition, table?.link_id);
}

/** Match the machine model's signs along the actual carrier's moving ancestors. */
export function carrier_mirrored(definition: Pick<MachineDefinition, 'tree'>, carrier: string | undefined): [boolean, boolean, boolean] {
    const { links, joints } = definition.tree;
    const mirrored: [boolean, boolean, boolean] = [false, false, false];
    let id = carrier;
    for (let depth = 0; id !== undefined && depth < links.length; depth++) {
        const link = links.find(one => one.link_id === id);
        const joint = joints.find(one => one.joint_id === link?.parent_joint);
        if (joint?.kind === 'prismatic') joint.axis_in_parent.forEach((part, axis) => { if (part !== 0) mirrored[axis] = true; });
        id = joint?.parent_link;
    }
    return mirrored;
}
