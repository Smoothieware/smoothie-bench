// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import { machine_pose } from '../three/workshop/machine_view';

/** The eight corners of a box, standing in for a machine's vertices. */
function corners_of(box: THREE.Box3): THREE.Vector3[] {
    return [0, 1, 2, 3, 4, 5, 6, 7].map(i => new THREE.Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z));
}

/** The machine's box seen by the camera the pose describes: its screen extent in normalised device coordinates. */
function seen(box: THREE.Box3, aspect: number, yaw = 0, pitch = 0.45): { min: THREE.Vector2; max: THREE.Vector2 } {
    const pose = machine_pose(corners_of(box), 45, aspect, yaw, pitch);
    const camera = new THREE.PerspectiveCamera(45, aspect, 0.01, 100);
    camera.position.set(pose.eye.x, pose.eye.y, pose.eye.z);
    camera.lookAt(pose.target.x, pose.target.y, pose.target.z);
    camera.updateMatrixWorld(true);
    const min = new THREE.Vector2(Infinity, Infinity);
    const max = new THREE.Vector2(-Infinity, -Infinity);
    for (let i = 0; i < 8; i++) {
        const point = new THREE.Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z).project(camera);
        min.min(point as unknown as THREE.Vector2); max.max(point as unknown as THREE.Vector2);
    }
    return { min, max };
}

describe('machine view framing', () => {
    it.each([[0.9, 0.2], [-2.1, 1.1], [3.1, 0.6]])('keeps the machine in view once orbited (yaw %f, pitch %f)', (yaw, pitch) => {
        const box = new THREE.Box3(new THREE.Vector3(0.4, 0.9, -0.2), new THREE.Vector3(1.3, 1.6, 0.35));
        const { min, max } = seen(box, 1.6, yaw, pitch);
        for (const value of [min.x, min.y, max.x, max.y]) expect(Math.abs(value)).toBeLessThanOrEqual(1);
        expect((min.x + max.x) / 2).toBeCloseTo(0, 2);
    });

    it.each([[1.8], [0.6], [1]])('keeps the whole machine in the window, centred, filling one side (aspect %f)', aspect => {
        const box = new THREE.Box3(new THREE.Vector3(0.4, 0.9, -0.2), new THREE.Vector3(1.3, 1.6, 0.35));
        const { min, max } = seen(box, aspect);
        for (const value of [min.x, min.y, max.x, max.y]) expect(Math.abs(value)).toBeLessThanOrEqual(1);
        expect((min.x + max.x) / 2).toBeCloseTo(0, 2);
        expect((min.y + max.y) / 2).toBeCloseTo(0, 2);
        expect(Math.max(max.x, max.y)).toBeGreaterThan(0.9);
    });
});
