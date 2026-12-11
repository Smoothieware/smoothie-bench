// External
import { Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import type { KinematicTreeDefinition, Transform } from '@shared-types/generated';
import { JointInterpolator, MAX_INTERPOLATED_SPEED } from '../three/interpolation';
import { KinematicTransforms, blend_joint_value, link_matrices, point_in_machine, transform_matrix } from '../three/kinematics';
import { MILL_TREE } from './fixtures';

const IDENTITY: Transform = { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] };

/** Asserts a vector equals the expected coordinates within 1e-9 mm. */
function expect_close(actual: Vector3, expected: [number, number, number]): void {
    expect(actual.x).toBeCloseTo(expected[0], 9);
    expect(actual.y).toBeCloseTo(expected[1], 9);
    expect(actual.z).toBeCloseTo(expected[2], 9);
}

/** A two-link tree with one revolute joint about Z (the shape of the Rust revolute tests). */
function rotor_tree(hub: [number, number, number], rotor_origin: [number, number, number]): KinematicTreeDefinition {
    return {
        root: 'hub',
        links: [
            { link_id: 'hub', parent_joint: null, origin: { translation: hub, rotation_euler_deg: [0, 0, 0] }, visual: [], collision: [], attachments: [] },
            { link_id: 'rotor', parent_joint: 'spin', origin: { translation: rotor_origin, rotation_euler_deg: [0, 0, 0] }, visual: [], collision: [], attachments: [] },
        ],
        joints: [{ joint_id: 'spin', parent_link: 'hub', kind: 'revolute', axis_in_parent: [0, 0, 1], value_source: { constant: { value: 0 } }, limits: null, scale: 1, offset: 0 }],
    } as KinematicTreeDefinition;
}

describe('kinematics (mirrors bench_machine tree tests)', () => {
    it('reuses live link poses across samples and updates their descendants', () => {
        const transforms = new KinematicTransforms(MILL_TREE);
        const initial = transforms.apply([0, 0, 0]);
        const z_slide = initial.get('z_slide') as Matrix4;
        expect_close(point_in_machine(z_slide, [0, 0, -40]), [0, 0, -40]);
        const next = transforms.apply([20, 10, -5]);
        expect(next.get('z_slide')).toBe(z_slide);
        expect_close(point_in_machine(z_slide, [0, 0, -40]), [10, 0, -45]);
    });
    it('should place the mill tool tip at (10, 0, -45) for x10 y20 z-5', () => {
        const poses = link_matrices(MILL_TREE, [20, 10, -5]);
        const z_slide = poses.get('z_slide') as Matrix4;
        expect_close(point_in_machine(z_slide, [0, 0, 0]), [10, 0, -5]);
        expect_close(point_in_machine(z_slide, [0, 0, -40]), [10, 0, -45]);
    });

    it('should give the tool position (10, -20, 55) in the part frame', () => {
        const poses = link_matrices(MILL_TREE, [20, 10, -5]);
        const part_frame = (poses.get('y_carriage') as Matrix4).clone().multiply(transform_matrix({ translation: [0, 0, -100], rotation_euler_deg: [0, 0, 0] }));
        const tip = point_in_machine(poses.get('z_slide') as Matrix4, [0, 0, -40]);
        expect_close(tip.applyMatrix4(part_frame.invert()), [10, -20, 55]);
    });

    it('should rotate a rotor point about Z to X, Y and -X at 0, 90 and 180 degrees', () => {
        const tree = rotor_tree([0, 0, 0], [0, 0, 0]);
        const expected: [number, [number, number, number]][] = [[0, [1, 0, 0]], [90, [0, 1, 0]], [180, [-1, 0, 0]]];
        for (const [angle, point] of expected) {
            expect_close(point_in_machine(link_matrices(tree, [angle]).get('rotor') as Matrix4, [1, 0, 0]), point);
        }
    });

    it('should rotate an offset rotor about its hub: hub + R(theta) (3, 0, 0)', () => {
        const tree = rotor_tree([10, 5, 0], [2, 0, 0]);
        for (const angle of [0, 30, 90, 135]) {
            const radians = (angle * Math.PI) / 180;
            const point = point_in_machine(link_matrices(tree, [angle]).get('rotor') as Matrix4, [1, 0, 0]);
            expect_close(point, [10 + 3 * Math.cos(radians), 5 + 3 * Math.sin(radians), 0]);
        }
    });

    it('should apply Euler angles as Rx(a) Ry(b) Rz(c) (intrinsic XYZ)', () => {
        const matrix = transform_matrix({ translation: [0, 0, 0], rotation_euler_deg: [90, 0, 90] });
        // Rz(90) maps X to Y, then Rx(90) maps Y to Z.
        expect_close(new Vector3(1, 0, 0).applyMatrix4(matrix), [0, 0, 1]);
        const translated = transform_matrix({ translation: [1, 2, 3], rotation_euler_deg: [0, 0, 0] });
        expect_close(new Vector3(0, 0, 0).applyMatrix4(translated), [1, 2, 3]);
        expect(transform_matrix(IDENTITY).equals(new Matrix4())).toBe(true);
    });

    it('should leave unreachable links out and treat missing values as zero', () => {
        const poses = link_matrices({ ...MILL_TREE, root: 'missing' }, []);
        expect(poses.size).toBe(0);
        expect_close(point_in_machine(link_matrices(MILL_TREE, []).get('z_slide') as Matrix4, [0, 0, 0]), [0, 0, 0]);
    });
});

describe('JointInterpolator', () => {
    it('should blend from the previous to the latest snapshot over one interval', () => {
        const interpolator = new JointInterpolator();
        interpolator.set_joints(['prismatic']);
        expect(interpolator.sample(0)).toEqual([]);
        interpolator.push([0], 0, 1000);
        expect(interpolator.sample(1000)).toEqual([0]);
        interpolator.push([10], 100_000, 1100);
        expect(interpolator.sample(1100)[0]).toBeCloseTo(0);
        expect(interpolator.sample(1150)[0]).toBeCloseTo(5);
        expect(interpolator.sample(1300)[0]).toBeCloseTo(10);
    });

    it('should snap on a reset (time going backwards) and above the speed limit', () => {
        const interpolator = new JointInterpolator();
        interpolator.set_joints(['prismatic']);
        interpolator.push([0], 100, 1000);
        interpolator.push([10], 0, 1100);
        expect(interpolator.sample(1100)).toEqual([10]);
        interpolator.push([20], 50, 1200);
        interpolator.set_speed(MAX_INTERPOLATED_SPEED + 1);
        expect(interpolator.sample(1200)).toEqual([20]);
    });

    it('should take the shortest arc for revolute joints', () => {
        expect(blend_joint_value('revolute', 350, 10, 0.5)).toBeCloseTo(360);
        expect(blend_joint_value('revolute', 10, 350, 0.5)).toBeCloseTo(0);
        expect(blend_joint_value('prismatic', 350, 10, 0.5)).toBeCloseTo(180);
    });
});
