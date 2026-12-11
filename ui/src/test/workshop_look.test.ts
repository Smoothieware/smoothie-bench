import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

import { build_outline } from '../three/workshop/outline';
import { apply_interface_scale } from '../workshop/interface_scale';

describe('workshop look', () => {
    it('outlines the edges of a box, thicker in high contrast', () => {
        const target = new THREE.Mesh(new THREE.BoxGeometry(1, 2, 3));
        const plain = build_outline(target, false);
        const strong = build_outline(target, true);
        expect(plain.children).toHaveLength(12);
        const thickness = (group: THREE.Group): number => new THREE.Box3().setFromObject(group.children[0]!).getSize(new THREE.Vector3()).y;
        expect(thickness(strong)).toBeGreaterThan(thickness(plain));
    });
    it('scales the interface through the root font and restores it', () => {
        apply_interface_scale(130);
        expect(document.documentElement.style.fontSize).toBe('130%');
        apply_interface_scale(100);
        expect(document.documentElement.style.fontSize).toBe('');
    });
});
