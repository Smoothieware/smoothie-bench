import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { build_item_visual } from '../three/workshop/item_visual';
import type { ShopEntry } from '@shared-types/generated';

const SHAPES: ShopEntry['visual']['shape'][] = ['box', 'cylinder', 'rod', 'sheet', 'cone', 'sphere', 'laptop', 'machine', 'spool', 'vise', 'pendant', 'parcel', 'handle'];

describe('build_item_visual', () => {
    it.each(SHAPES)('draws %s inside its size box', shape => {
        const size_mm: [number, number, number] = [300, 200, 100];
        const group = build_item_visual({ size_mm, visual: { shape, color: '#336699', accent: '#cc9933' } });
        expect(group.children.length).toBeGreaterThan(0);
        const box = new THREE.Box3().setFromObject(group);
        const size = box.getSize(new THREE.Vector3());
        // The visual never exceeds its box by more than 3 per cent (tape and screens may poke out slightly).
        expect(size.x).toBeLessThanOrEqual(0.3 * 1.03 + 0.01);
        expect(size.y).toBeLessThanOrEqual(0.1 * 1.03 + 0.01);
        expect(size.z).toBeLessThanOrEqual(0.2 * 1.03 + 0.02);
        expect(size.x).toBeGreaterThan(0.01);
    });
});

describe('tube stock', () => {
    it('is hollow: its vertices include a ring at the bore radius and none inside it', () => {
        const group = build_item_visual({ size_mm: [25, 25, 100], bore_mm: 19, visual: { shape: 'tube', color: '#aab', accent: '#889' } });
        const body = group.children[0] as THREE.Mesh;
        const position = body.geometry.getAttribute('position');
        let inner = Infinity;
        for (let i = 0; i < position.count; i++) inner = Math.min(inner, Math.hypot(position.getX(i), position.getY(i)));
        expect(inner).toBeCloseTo(0.0095, 4);
    });
});

describe('machine items before their definition arrives', () => {
    it('show only a neutral size box named visual:machine, never a stylised machine', () => {
        const group = build_item_visual({ id: 'haas_vf2', name: 'Haas VF-2', kind: 'machine', size_mm: [300, 200, 100], visual: { shape: 'machine', color: '#336699', accent: '#cc9933' } });
        expect(group.name).toBe('visual:machine');
        expect(group.children.map(child => child.name).sort()).toEqual(['body', 'outline_lines']);
        const size = new THREE.Box3().setFromObject(group).getSize(new THREE.Vector3());
        expect(size.x).toBeCloseTo(0.3, 3);
        expect(size.y).toBeCloseTo(0.1, 3);
        expect(size.z).toBeCloseTo(0.2, 3);
    });
});
