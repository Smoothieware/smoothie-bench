import { describe, expect, it } from 'vitest';

import { cable_points } from '../three/workshop/workshop_layout';

describe('cable', () => {
    it('keeps its ends, sags below the straight line and stays above the floor', () => {
        const points = cable_points({ x: 0, y: 0.9, z: 0 }, { x: 1.2, y: 0.9, z: 0 }, 1.5);
        expect(points[0]).toEqual({ x: 0, y: 0.9, z: 0 });
        expect(points.at(-1)?.x).toBeCloseTo(1.2);
        const middle = points[12];
        expect(middle?.y).toBeLessThan(0.9);
        expect(Math.min(...points.map(point => point.y))).toBeGreaterThanOrEqual(0.01);
    });
    it('is straight when it has no slack and never produces NaN for identical ends', () => {
        const straight = cable_points({ x: 0, y: 1, z: 0 }, { x: 1, y: 1, z: 0 }, 0.5);
        expect(straight.every(point => Math.abs(point.y - 1) < 1e-9)).toBe(true);
        const same = cable_points({ x: 1, y: 1, z: 1 }, { x: 1, y: 1, z: 1 }, 2);
        expect(same.every(point => Number.isFinite(point.y))).toBe(true);
    });
});
