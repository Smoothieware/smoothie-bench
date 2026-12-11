// External
import { BufferAttribute, Color, Group, LineSegments } from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import { TrailRenderer } from '../three/TrailRenderer';
import type { ToolPathPoint, ToolPathState } from '@shared-types/generated';

/** Constructs machine-frame test motion. */
function point(x: number, sim_time_us: number, state: ToolPathState = 'rapid'): ToolPathPoint {
    return { position_mm: [x, 0, 0], sim_time_us, state };
}

describe('toolpath trail geometry', () => {
    it('keeps independent segments when the ring wraps and bounds the upload', () => {
        const group = new Group();
        const trail = new TrailRenderer(group, 2);
        const line = group.children[0];
        expect(line).toBeInstanceOf(LineSegments);
        if (!(line instanceof LineSegments)) throw new Error('missing trail geometry');
        const geometry = line.geometry;
        for (const x of [0, 1, 2, 3]) trail.push(point(x, x * 100, x === 3 ? 'cutting' : 'rapid'));
        const vertices = geometry.getAttribute('position');
        expect([0, 1, 2, 3].map(index => vertices.getX(index))).toEqual([2, 3, 1, 2]);
        expect(geometry.drawRange.count).toBe(4);
        expect(vertices).toBeInstanceOf(BufferAttribute);
        if (!(vertices instanceof BufferAttribute)) throw new Error('missing position buffer');
        expect(vertices.updateRanges).toEqual([{ start: 0, count: 12 }]);
        expect(geometry.getAttribute('color').getX(0)).toBeCloseTo(new Color('#fb923c').r);
        trail.dispose();
        expect(group.children).toHaveLength(0);
    });

    it('samples by position, state, or elapsed time, and clears on backward seeks', () => {
        const group = new Group();
        const trail = new TrailRenderer(group, 8);
        const line = group.children[0];
        if (!(line instanceof LineSegments)) throw new Error('missing trail geometry');
        trail.push(point(0, 0));
        trail.push(point(0.01, 100));
        expect(line.geometry.drawRange.count).toBe(0);
        trail.push(point(0.01, 100_000));
        trail.push(point(0.01, 100_001, 'probing'));
        expect(line.geometry.drawRange.count).toBe(4);
        trail.push(point(5, 1));
        expect(line.geometry.drawRange.count).toBe(0);
        trail.push(point(6, 2));
        expect(line.geometry.getAttribute('position').getX(0)).toBe(5);
        trail.set_visible(false);
        expect(line.visible).toBe(false);
        trail.dispose();
    });

    it('retains the newest coloured segments when lowering and raising viewport quality', () => {
        const group = new Group();
        const trail = new TrailRenderer(group, 3);
        const line = group.children[0];
        if (!(line instanceof LineSegments)) throw new Error('missing trail geometry');
        for (const x of [0, 1, 2, 3, 4]) trail.push(point(x, x * 100, x === 4 ? 'cutting' : 'rapid'));
        trail.resize(2);
        const geometry = line.geometry;
        const positions = () => geometry.getAttribute('position');
        expect([0, 1, 2, 3].map(index => positions().getX(index))).toEqual([2, 3, 3, 4]);
        expect(geometry.getAttribute('color').getX(2)).toBeCloseTo(new Color('#fb923c').r);
        trail.resize(5);
        trail.push(point(5, 500));
        expect(geometry.drawRange.count).toBe(6);
        expect([0, 1, 2, 3, 4, 5].map(index => positions().getX(index))).toEqual([2, 3, 3, 4, 4, 5]);
        trail.dispose();
    });
});
