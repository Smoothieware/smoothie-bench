// External
import { Group, InstancedMesh } from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import { MILL_TREE } from './fixtures';
import { frame_contact } from '../three/frame_contact';
import { FrameImpact } from '../three/FrameImpact';

describe('machine frame contact', () => {
    it('finds the overlapping stop face on either side of the moving table', () => {
        const tree = structuredClone(MILL_TREE);
        tree.links[0]!.collision = [325, -25].map(y => ({
            shape: { box: { size: [10, 10, 10] } }, conductive: false,
            offset: { translation: [80, y, -110], rotation_euler_deg: [0, 0, 0] },
        }));
        for (const positive of [true, false]) {
            const point = frame_contact(tree, { joint: 0, positive, values: [positive ? 20 : -20, 0, 0] });
            expect(point?.[0]).toBeCloseTo(80);
            expect(point?.[1]).toBeCloseTo(positive ? 320 : -20);
            expect(point?.[2]).toBeCloseTo(-110);
        }
    });
    it('shakes only the impacted root, sheds sparks once and settles exactly', () => {
        const root = new Group();
        const effect = new FrameImpact(root);
        const sample = { impact_us: 100, sim_us: 200, contact: [100, 25, 30] as const };
        expect(effect.observe(sample)).toBe(true);
        const start = performance.now();
        expect(effect.advance(start + 40)).toBe(true);
        expect(root.position.length()).toBeGreaterThan(0);
        const sparks = root.getObjectByName('frame-impact');
        expect(sparks).toBeInstanceOf(InstancedMesh);
        expect(sparks?.position.toArray()).toEqual(sample.contact);
        expect(effect.observe(sample)).toBe(false);
        effect.advance(start + 550);
        expect(root.children).toHaveLength(0);
        expect(root.position.length()).toBe(0);
        expect(effect.advance(start + 560)).toBe(false);
        expect(effect.observe({ ...sample, impact_us: 101, sim_us: 900_000 })).toBe(false);
        effect.dispose();
    });
});
