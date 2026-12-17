// External
import { describe, expect, it } from 'vitest';

// Ours
import { angle_between, front_of_heading, part_at, rotation_of_heading, snap_deg, turned_heading, wrap_deg } from '../three/workshop/turn_gizmo_math';
import type { GizmoLayout } from '../three/workshop/turn_gizmo_math';

const LAYOUT: GizmoLayout = { radius: 1, heading_deg: 0, reach: 0.1, arrow_radius: 1.4 };

describe('turn gizmo maths', () => {
    it('wraps and snaps headings', () => {
        expect(wrap_deg(190)).toBe(-170);
        expect(wrap_deg(-190)).toBe(170);
        expect(wrap_deg(360)).toBe(0);
        expect(snap_deg(12, 5)).toBe(10);
        expect(snap_deg(22, 45)).toBe(0);
        expect(snap_deg(23, 45)).toBe(45);
    });

    it('measures the shortest angle between two directions', () => {
        expect(angle_between(0.1, 0.3)).toBeCloseTo(0.2);
        expect(angle_between(Math.PI - 0.1, -Math.PI + 0.1)).toBeCloseTo(0.2);
    });

    it('follows the pointer: the front of the item stays under it as it turns', () => {
        // The pointer goes a quarter turn round the centre; the front, which started at heading 0, must end up under it.
        const start = front_of_heading(0, 1);
        const swept = Math.PI / 2;
        const pointer = { x: start.x * Math.cos(swept) - start.z * Math.sin(swept), z: start.x * Math.sin(swept) + start.z * Math.cos(swept) };
        const heading = turned_heading(0, swept, false);
        const front = front_of_heading(heading, 1);
        expect(heading).toBe(90);
        expect(front.x).toBeCloseTo(pointer.x);
        expect(front.z).toBeCloseTo(pointer.z);
        expect(rotation_of_heading(90)).toBeCloseTo(-Math.PI / 2);
    });

    it('snaps a drag to five degrees, or to an eighth of a turn with Shift', () => {
        expect(turned_heading(0, (13 * Math.PI) / 180, false)).toBe(15);
        expect(turned_heading(0, (13 * Math.PI) / 180, true)).toBe(0);
        expect(turned_heading(170, (30 * Math.PI) / 180, false)).toBe(-160);
    });

    it('finds the part of the gizmo under a point', () => {
        expect(part_at({ x: 0, z: 1 }, LAYOUT)).toBe('knob');
        expect(part_at({ x: 1.05, z: 0 }, LAYOUT)).toBe('ring');
        expect(part_at({ x: 1.4, z: 0.02 }, LAYOUT)).toBe('arrow');
        expect(part_at({ x: 0, z: 0 }, LAYOUT)).toBeNull();
        expect(part_at({ x: 0, z: 2 }, LAYOUT)).toBeNull();
    });
});
