// External
import { Euler, MathUtils, Matrix4, Quaternion, Vector3 } from 'three';

// Ours
import type { JointDefinition, KinematicTreeDefinition, Transform } from '@shared-types/generated';

/**
 * Pose math of the kinematic tree, mirroring `bench_machine::tree` (pure, no WebGL, unit-tested headless):
 * - a definition `Transform` is a translation in mm, then an intrinsic XYZ Euler rotation in degrees,
 *   `R = Rx(a) · Ry(b) · Rz(c)` (Three.js Euler order `'XYZ'` builds exactly this matrix);
 * - the root link pose is its origin;
 * - a child link pose is `parent pose · motion(joint value) · child origin`;
 * - prismatic motion translates along the unit joint axis by the value (mm), revolute motion rotates about
 *   it by the value (degrees), fixed joints do not move.
 * Joint values arrive already scaled and offset by the simulator (`MachineStateView.joint_values`, indexed
 * in the definition's joint order), so no scale or offset is applied here.
 */

/** A definition transform as a matrix. */
export function transform_matrix(transform: Transform): Matrix4 {
    const [tx, ty, tz] = transform.translation;
    const [a, b, c] = transform.rotation_euler_deg;
    const rotation = new Quaternion().setFromEuler(
        new Euler(MathUtils.degToRad(a ?? 0), MathUtils.degToRad(b ?? 0), MathUtils.degToRad(c ?? 0), 'XYZ'),
    );
    return new Matrix4().compose(new Vector3(tx ?? 0, ty ?? 0, tz ?? 0), rotation, new Vector3(1, 1, 1));
}

/** The immutable part of each reachable child link's transform. */
interface LinkBinding {
    joint_index: number;
    kind: JointDefinition['kind'];
    axis: Vector3;
    origin: Matrix4;
    parent: Matrix4;
    pose: Matrix4;
}

/**
 * Precomputes attachment links and normalised axes once. Each update uses the same matrices in parent-first order.
 */
export class KinematicTransforms {
    private readonly poses = new Map<string, Matrix4>();
    private readonly bindings: LinkBinding[] = [];
    private readonly motion = new Matrix4();

    /** Binds reachable links in the definition and keeps their published joint indices. */
    public constructor(tree: KinematicTreeDefinition) {
        const root = tree.links.find(link => link.link_id === tree.root);
        if (root === undefined) return;
        const children = new Map(tree.links.filter(link => link.parent_joint != null).map(link => [link.parent_joint, link]));
        const joints_by_parent = new Map<string, number[]>();
        for (const [index, joint] of tree.joints.entries()) {
            const siblings = joints_by_parent.get(joint.parent_link) ?? [];
            siblings.push(index);
            joints_by_parent.set(joint.parent_link, siblings);
        }
        this.poses.set(root.link_id, transform_matrix(root.origin));
        const pending = [root.link_id];
        for (const parent_id of pending) {
            const parent = this.poses.get(parent_id);
            if (parent === undefined) continue;
            for (const joint_index of joints_by_parent.get(parent_id) ?? []) {
                const joint = tree.joints[joint_index];
                if (joint === undefined) continue;
                const child = children.get(joint.joint_id);
                if (child === undefined || this.poses.has(child.link_id)) continue;
                const axis = new Vector3(...joint.axis_in_parent).normalize();
                const pose = new Matrix4();
                this.bindings.push({
                    joint_index, kind: axis.lengthSq() === 0 ? 'fixed' : joint.kind, axis,
                    origin: transform_matrix(child.origin), parent, pose,
                });
                this.poses.set(child.link_id, pose);
                pending.push(child.link_id);
            }
        }
    }

    /** Updates the reusable poses in the machine frame from the simulator's joint values. */
    public apply(joint_values: readonly number[]): Map<string, Matrix4> {
        for (const { joint_index, kind, axis, origin, parent, pose } of this.bindings) {
            const value = joint_values[joint_index] ?? 0;
            pose.copy(parent);
            if (kind !== 'fixed' && value !== 0 && Number.isFinite(value)) {
                if (kind === 'prismatic') this.motion.makeTranslation(axis.x * value, axis.y * value, axis.z * value);
                else this.motion.makeRotationAxis(axis, MathUtils.degToRad(value));
                pose.multiply(this.motion);
            }
            pose.multiply(origin);
        }
        return this.poses;
    }
}

/** Evaluates one independent pose map. For a live sequence, reuse KinematicTransforms. */
export function link_matrices(tree: KinematicTreeDefinition, joint_values: readonly number[]): Map<string, Matrix4> {
    return new KinematicTransforms(tree).apply(joint_values);
}

/** A point given in a link's frame, expressed in the machine frame. */
export function point_in_machine(pose: Matrix4, local: readonly [number, number, number]): Vector3 {
    return new Vector3(local[0], local[1], local[2]).applyMatrix4(pose);
}

/** Linear blend of two joint values; revolute joints take the shortest arc. */
export function blend_joint_value(kind: JointDefinition['kind'], from: number, to: number, t: number): number {
    if (kind !== 'revolute') {
        return from + (to - from) * t;
    }
    const delta = ((((to - from) % 360) + 540) % 360) - 180;
    return from + delta * t;
}
