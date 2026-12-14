import { describe, expect, it } from 'vitest';
import { level_above, pose_for } from '../three/workshop/camera_levels';
import { bench_frames } from '../three/workshop/workshop_layout';
import type { Slot } from '@shared-types/generated';

const bench = (id: string): Slot => ({ slot_id: id, label: id, kind: { workbench: { width_mm: 1200, depth_mm: 700, height_mm: 900, wall_columns: 40, wall_rows: 30, drawers: [{ inner_x_mm: 600, inner_y_mm: 500, inner_z_mm: 120, mass_limit_g: 15000 }], leg_mm: 0 } } }) as unknown as Slot;

describe('row view', () => {
    it('centres on the whole row and stands further back than one bench', () => {
        const frames = bench_frames([bench('a'), bench('b'), bench('c')]);
        const first = frames[0];
        const last = frames[2];
        if (first === undefined || last === undefined) throw new Error('no frames');
        const one = pose_for('overview', first, 40, 1.6);
        const all = pose_for('row', first, 40, 1.6, frames);
        expect(all.target.x).toBeCloseTo((first.left_x + last.left_x + last.width) / 2, 6);
        expect(all.eye.z).toBeGreaterThan(one.eye.z);
        expect(Number.isFinite(all.eye.y)).toBe(true);
    });
    it('goes back to a single bench on Escape', () => {
        expect(level_above('row')).toBe('overview');
        expect(level_above('overview')).toBeNull();
    });
});
