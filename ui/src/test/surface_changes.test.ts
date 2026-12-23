// External
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import { capture_change_samples, surface_change } from '../three/workshop/surface_changes';

describe('surface changes', () => {
    it('uses one representative for repeated triangles in the same display cell', () => {
        const geometry = new THREE.BufferGeometry();
        const positions = new Float32Array(33_000 * 9);
        for (let at = 0; at < positions.length; at += 9) {
            positions.set([0, 0, 0, 0.1, 0, 0, 0, 0.1, 0], at);
        }
        geometry.setAttribute('position', new THREE.BufferAttribute(positions, 3));
        const material = new THREE.MeshBasicMaterial();
        const mesh = new THREE.Mesh(geometry, material);
        const samples = capture_change_samples([{ mesh, matrix: new THREE.Matrix4(), spacing: 1, baseline: false }]);
        expect(samples).toHaveLength(1);
        geometry.dispose();
        material.dispose();
    });
    it('marks a removed original surface and a new cut wall', () => {
        expect(surface_change(true, [1, 0], [0, 0])).toBe(0xc8763c);
        expect(surface_change(false, [1, 1], [1, 0])).toBe(0xc8763c);
    });

    it('distinguishes a new deposit from a replacement material', () => {
        expect(surface_change(false, [0, 2], [0, 0])).toBe(0x3c8ce6);
        expect(surface_change(false, [1, 2], [0, 0])).toBe(0x9a5cd6);
    });

    it('leaves physically unchanged surfaces uncoloured', () => {
        expect(surface_change(true, [1, 1], [0, 0])).toBeNull();
        expect(surface_change(false, [1, 1], [0, 0])).toBeNull();
    });
});
