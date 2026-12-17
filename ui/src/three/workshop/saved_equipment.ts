// Ours
import type { KinematicTreeDefinition, VisualDefinition } from '@shared-types/generated';

/** Recognise the original mill_frame.control_box and vfd assemblies by their
 * complete housing sequence. Never move a loose part just because it fits. */
function box(part: VisualDefinition | undefined, dimensions: string): boolean {
    return !!part && 'box' in part.shape && part.shape.box.size.join(',') === dimensions;
}

/** Separate floor-mounted controls in delivered templates for display only.
 * Keep the original joint order so the live pose stream remains valid. */
export function saved_equipment(tree: KinematicTreeDefinition): KinematicTreeDefinition {
    if (tree.links.some(link => link.link_id === 'wall_equipment') || tree.joints.some(j => j.joint_id === 'wall_mount')) return tree;
    const frame = tree.links.find(link => link.link_id === tree.root);
    if (!frame) return tree;
    const parts = frame.visual;
    const start = parts.findIndex((part, i) => box(part, '170,240,6') && box(parts[i+1], '6,240,70')
        && box(parts[i+2], '6,240,70') && box(parts[i+3], '170,6,70') && box(parts[i+4], '170,6,90'));
    const drive = parts.findIndex((part, i) => box(part, '130,120,190') && box(parts[i+1], '100,4,60')
        && box(parts[i+2], '70,2,24') && box(parts[i+10], '132,6,3'));
    if (start < 0 || drive < 0) return tree;
    const count = [75, 80].find(n => {
        const last = parts[start+n-1];
        return box(parts[start+n-4], '54,40,54') && last && 'sphere' in last.shape && last.shape.sphere.radius === 17;
    });
    if (!count || drive < start + count) return tree;

    const [cx, cy, cz] = parts[start]!.offset.translation;
    const [dx, dy, dz] = parts[drive]!.offset.translation;
    const side = cx < 0 ? -1 : 1;
    const visual: VisualDefinition[] = [{
        shape: { box: { size: [460, 18, 360] } }, color: [0.46, 0.32, 0.18, 1], material_name: 'wall',
        offset: { translation: [side*400, 9, 0], rotation_euler_deg: [0,0,0] },
    }];
    for (const part of parts.slice(start, start+count)) {
        const [x,y,z] = part.offset.translation;
        const [a,b,c] = part.offset.rotation_euler_deg;
        visual.push({ ...part, offset: { translation: [side*400-110+x-cx, cz-z-3, y-cy], rotation_euler_deg: [a+90,b,c] } });
    }
    for (const part of parts.slice(drive, drive+11)) {
        const [x,y,z] = part.offset.translation;
        visual.push({ ...part, offset: { ...part.offset, translation: [side*400+130+x-dx, y-dy-66, z-dz] } });
    }
    const links = tree.links.map(link => link === frame ? { ...link, visual: parts.filter((_, i) =>
        (i < start || i >= start+count) && (i < drive || i >= drive+11)) } : link);
    links.push({ link_id: 'wall_equipment', parent_joint: 'wall_mount', visual, collision: [], attachments: [],
        origin: { translation: [0,0,0], rotation_euler_deg: [0,0,0] } });
    return { ...tree, links, joints: [...tree.joints, {
        joint_id: 'wall_mount', parent_link: tree.root, kind: 'fixed', axis_in_parent: [0,0,1],
        value_source: { constant: { value: 0 } }, limits: null, scale: 1, offset: 0,
    }] };
}
