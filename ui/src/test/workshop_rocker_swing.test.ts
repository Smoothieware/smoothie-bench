import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { ROCKER_TILT, set_rocker_pending, step_rockers, swing_angle } from '../three/workshop/rocker_swing';

function panel(angle: number): THREE.Group {
    const group = new THREE.Group();
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1));
    mesh.name = 'power';
    mesh.position.z = 0.015;
    mesh.rotation.x = angle;
    group.add(mesh);
    return group;
}

describe('rocker swing', () => {
    it('crosses the full range in 100 ms and stops on the target', () => {
        expect(swing_angle(-ROCKER_TILT, ROCKER_TILT, 50, false)).toBeCloseTo(0, 6);
        expect(swing_angle(-ROCKER_TILT, ROCKER_TILT, 100, false)).toBe(ROCKER_TILT);
        expect(swing_angle(-ROCKER_TILT, ROCKER_TILT, 1, true)).toBe(ROCKER_TILT);
    });
    it('tips towards the opposite state while pending and swings back after a refusal', () => {
        const root = panel(-ROCKER_TILT);
        set_rocker_pending(root, true);
        expect(step_rockers([root], 100, false)).toBe(true);
        expect(root.children[0]!.rotation.x).toBe(ROCKER_TILT);
        set_rocker_pending(root, false);
        step_rockers([root], 100, false);
        expect(root.children[0]!.rotation.x).toBe(-ROCKER_TILT);
        expect(step_rockers([root], 16, false)).toBe(false);
    });
    it('leaves a rebuilt panel at its real state', () => {
        const rebuilt = panel(ROCKER_TILT);
        set_rocker_pending(rebuilt, false);
        expect(step_rockers([rebuilt], 100, false)).toBe(false);
        expect(rebuilt.children[0]!.rotation.x).toBe(ROCKER_TILT);
    });
});
