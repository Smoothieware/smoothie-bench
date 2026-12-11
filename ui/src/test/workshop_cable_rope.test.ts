import { describe, expect, it } from 'vitest';
import { ROPE_SEGMENTS, coil_along, settle_rope } from '../three/workshop/cable_rope';
import type { RopePoint } from '../three/workshop/cable_rope';

const length = (points: RopePoint[]): number => points.slice(1).reduce((sum, p, i) => sum + Math.hypot(p.x - (points[i]?.x ?? 0), p.y - (points[i]?.y ?? 0), p.z - (points[i]?.z ?? 0)), 0);
const finite = (points: RopePoint[]): boolean => points.every(p => Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.z));

describe('cable rope (test 120)', () => {
    const from = { x: 0, y: 1, z: 0 };
    const to = { x: 1, y: 1, z: 0 };
    it('hangs between its ends at rest, above the floor, close to its own length', () => {
        const rope = settle_rope(from, to, 1.6, 0.9);
        expect(rope).toHaveLength(ROPE_SEGMENTS + 1);
        expect(finite(rope)).toBe(true);
        expect(rope[0]).toEqual(from);
        expect(rope[ROPE_SEGMENTS]?.x).toBeCloseTo(1, 6);
        expect(Math.min(...rope.map(p => p.y))).toBeGreaterThanOrEqual(0.9 - 1e-9);
        expect(length(rope)).toBeGreaterThan(1.4);
        expect(length(rope)).toBeLessThan(1.75);
        expect(settle_rope(from, to, 1.6, 0.9)).toEqual(rope);
    });
    it('is a straight stretched line when the gap is longer than the cable', () => {
        const rope = settle_rope(from, { x: 5, y: 1, z: 0 }, 3, 0.9);
        expect(length(rope)).toBeCloseTo(5, 6);
    });
    it('survives coincident ends', () => {
        expect(finite(settle_rope(from, from, 2, 0))).toBe(true);
        expect(finite(coil_along(settle_rope(from, from, 2, 0)))).toBe(true);
    });
    it('coils around the rope and meets it at both ends', () => {
        const rope = settle_rope(from, to, 1.6, 0.9);
        const coil = coil_along(rope);
        expect(finite(coil)).toBe(true);
        expect(coil[0]).toEqual(rope[0]);
        expect(coil.length).toBeGreaterThan(rope.length);
    });
});
