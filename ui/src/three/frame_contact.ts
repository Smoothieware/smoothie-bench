// External
import { Box3, Matrix4, Quaternion, Vector3 } from 'three';

// Ours
import type { KinematicTreeDefinition, LinkDefinition, Shape } from '@shared-types/generated';
import { link_matrices, transform_matrix } from './kinematics';
import { PLACEHOLDER_SIZE_MM } from './shapes';

/** Primitive extents without constructing render buffers on impact. */
function size(shape: Shape): Vector3 {
    if ('box' in shape) return new Vector3(...shape.box.size);
    if ('sphere' in shape) return new Vector3().setScalar(2 * shape.sphere.radius);
    if ('mesh_file' in shape) return new Vector3().setScalar(PLACEHOLDER_SIZE_MM);
    if ('triangle_prism' in shape) return new Vector3(shape.triangle_prism.side, shape.triangle_prism.side, shape.triangle_prism.height);
    const round = 'capsule' in shape ? shape.capsule : shape.cylinder;
    const d = 2 * round.radius;
    return new Vector3(d, d, round.height + ('capsule' in shape ? d : 0));
}

/** In travel coordinates the moving face is always +Z. Minimise the gap to a
 * facing stop, excluding rails that run through the carriage. */
function nearest_face(moving: Box3[], fixed: Box3[]): Vector3 | null {
    let best = Infinity;
    let point: Vector3 | null = null;
    const front = moving.sort((a, b) => b.max.z - a.max.z)[0];
    if (!front) return null;
    // A concealed bolt near the middle of a long table can be closer to a rail
    // than the end plate is to its stop. Only the leading hardware can strike.
    const length = front.max.z - Math.min(...moving.map(box => box.min.z));
    for (const a of moving) {
        if (front.max.z - a.max.z > Math.min(20, length * 0.1)) continue;
        for (const b of fixed) {
            const dz = b.min.z - a.max.z;
            if (b.max.z < a.max.z || dz < -2) continue;
            const x0 = Math.max(a.min.x, b.min.x);
            const x1 = Math.min(a.max.x, b.max.x);
            const y0 = Math.max(a.min.y, b.min.y);
            const y1 = Math.min(a.max.y, b.max.y);
            const distance = dz ** 2 + Math.max(0, x0 - x1) ** 2 + Math.max(0, y0 - y1) ** 2;
            if (distance >= best) continue;
            best = distance;
            point = new Vector3((x0 + x1) / 2, (y0 + y1) / 2, a.max.z).clamp(a.min, a.max);
        }
    }
    if (point) return point;
    return front.getCenter(new Vector3()).setZ(front.max.z);
}

/** Resolve physical carriages, including empty intermediate XYZ links and nested slides. */
export function frame_contact(tree: KinematicTreeDefinition, hit: { joint: number; positive: boolean; values: readonly number[] }): [number, number, number] | null {
    const joint = tree.joints[hit.joint];
    if (!joint) return null;
    const poses = link_matrices(tree, hit.values);
    const parent = poses.get(joint.parent_link);
    if (!parent) return null;
    const axis = new Vector3(...joint.axis_in_parent).transformDirection(parent);
    const pivot = new Vector3().setFromMatrixPosition(parent);
    const hardware = (link: LinkDefinition): boolean => !!(link.collision.length || link.visual.length);
    let links = tree.links.filter(link => link.parent_joint === joint.joint_id);
    for (let depth = 0; depth < tree.links.length && links.length && !links.some(hardware); depth += 1) {
        const children = tree.joints.filter(j => links.some(l => l.link_id === j.parent_link));
        links = tree.links.filter(l => children.some(j => l.parent_joint === j.joint_id));
    }
    const ancestors: LinkDefinition[] = [];
    let base = tree.links.find(l => l.link_id === joint.parent_link);
    while (base && ancestors.length < tree.links.length) {
        ancestors.push(base);
        const id: string | undefined = tree.joints.find(j => j.joint_id === base?.parent_joint)?.parent_link;
        base = tree.links.find(l => l.link_id === id);
    }
    /** Project both sides into the same local travel frame. */
    function bounds(parts: LinkDefinition[], rotation: Matrix4): Box3[] {
        return parts.flatMap(link => {
            const pose = poses.get(link.link_id);
            if (!pose) return [];
            const matrix = rotation.clone().multiply(pose);
            return (link.collision.length ? link.collision : link.visual).map(part =>
                new Box3().setFromCenterAndSize(new Vector3(), size(part.shape)).applyMatrix4(matrix.clone().multiply(transform_matrix(part.offset))));
        });
    }
    if (joint.kind === 'revolute') {
        const boxes = bounds(links, new Matrix4());
        const rim = boxes.sort((a, b) => b.distanceToPoint(pivot) - a.distanceToPoint(pivot))[0];
        if (rim) axis.cross(rim.getCenter(new Vector3()).sub(pivot)).normalize();
        if (!axis.lengthSq()) return pivot.toArray();
    }
    if (!hit.positive) axis.negate();
    const rotation = new Matrix4().makeRotationFromQuaternion(new Quaternion().setFromUnitVectors(axis, new Vector3(0, 0, 1)));
    const contact = nearest_face(bounds(links, rotation), bounds(ancestors, rotation));
    return contact?.applyMatrix4(rotation.invert()).toArray() ?? pivot.toArray();
}
