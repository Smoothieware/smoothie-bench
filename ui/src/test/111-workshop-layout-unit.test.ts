// External
import { describe, expect, it } from 'vitest';

// Ours
import type { Slot } from '@shared-types/generated';
import { blend, level_above, pose_for } from '../three/workshop/camera_levels';
import { bench_frames, bench_slot_of, drawer_at, item_centre, on_machine_centre, surface_position_mm, wall_cell_at, drawer_rows } from '../three/workshop/workshop_layout';

/** A standard bench slot as the server sends it. */
function slot(slot_id: string): Slot {
    return {
        slot_id, label: slot_id,
        kind: { workbench: { model: 'standard', width_mm: 1500, depth_mm: 700, height_mm: 900, wall_columns: 75, wall_rows: 50, drawers: [{ inner_x_mm: 600, inner_y_mm: 500, inner_z_mm: 120, mass_limit_g: 15000 }, { inner_x_mm: 600, inner_y_mm: 500, inner_z_mm: 120, mass_limit_g: 15000 }, { inner_x_mm: 600, inner_y_mm: 500, inner_z_mm: 120, mass_limit_g: 15000 }] } },
    } as unknown as Slot;
}

describe('workshop layout', () => {
    it('keeps the reel over the bench beside a tall printer', () => {
        const centre = on_machine_centre({ x: 0, y: 1.3, z: 0 }, [500, 500, 800], 'spool', [200, 70, 200]);
        expect(centre.x).toBeCloseTo(0.37);
        expect(centre.y - 0.1 - 0.015).toBeCloseTo(0.9);
    });
    it('centres the benches on x = 0 with a gap between them', () => {
        const frames = bench_frames([slot('a'), slot('b')]);
        expect(frames).toHaveLength(2);
        const first = frames[0];
        const second = frames[1];
        if (first === undefined || second === undefined) throw new Error('missing frame');
        expect(second.left_x - (first.left_x + first.width)).toBeCloseTo(0.0625, 6);
        expect(first.left_x + (second.left_x + second.width - first.left_x) / 2).toBeCloseTo(0, 6);
    });

    it('puts a surface item on the top and returns null for the trash', () => {
        const frames = bench_frames([slot('a')]);
        const at = item_centre(frames, { surface: { slot: 'a', x_mm: 200, y_mm: 250, yaw_deg: 0, stacked_on: null } }, [100, 100, 50]);
        expect(at?.y).toBeCloseTo(0.9 + 0.025, 6);
        expect(item_centre(frames, 'trash', [100, 100, 50])).toBeNull();
    });

    it('maps a point on the top back to millimetres', () => {
        const frame = bench_frames([slot('a')])[0];
        if (frame === undefined) throw new Error('missing frame');
        const at = surface_position_mm(frame, frame.left_x + 0.2, frame.depth / 2 - 0.25);
        expect(at.x_mm).toBeCloseTo(200, 3);
        expect(at.y_mm).toBeCloseTo(250, 3);
    });

    it('puts a drawer item on the floor of the drawer, counted from its inside left and front', () => {
        const frame = bench_frames([slot('a')])[0];
        if (frame === undefined) throw new Error('missing frame');
        const at = item_centre([frame], { drawer: { slot: 'a', drawer: 1, x_mm: 100, y_mm: 200, yaw_deg: 0 } }, [100, 100, 20]);
        expect(at?.x).toBeCloseTo(frame.left_x + 0.02 + 0.1, 6);
        expect(at?.z).toBeCloseTo(frame.depth / 2 + 0.02 + 0.2, 6);
        expect(at?.y).toBeCloseTo(drawer_rows(frame)[1]!.bottom + 0.01 + 0.01, 6);
    });

    it('names the bench of a part from any depth of the bench group', () => {
        const leaf = { name: 'drawer:0', parent: { name: 'drawerbox:0', parent: { name: 'bench:slot_9', parent: null } } };
        expect(bench_slot_of(leaf)).toBe('slot_9');
        expect(bench_slot_of({ name: 'x', parent: null })).toBeNull();
    });

    it('finds no wall cell or drawer outside the bench parts', () => {
        const frame = bench_frames([slot('a')])[0];
        if (frame === undefined) throw new Error('missing frame');
        expect(wall_cell_at(frame, frame.left_x - 5, 1)).toBeNull();
        expect(drawer_at(frame, 5)).toBeNull();
    });
});

describe('camera levels', () => {
    it('steps up one level at a time and stops at the overview', () => {
        expect(level_above('drawers')).not.toBeNull();
        expect(level_above('overview')).toBeNull();
    });

    it('blends poses between their endpoints', () => {
        const frame = bench_frames([slot('a')])[0];
        if (frame === undefined) throw new Error('missing frame');
        const from = pose_for('overview', frame, 40, 16 / 9);
        const to = pose_for('surface', frame, 40, 16 / 9);
        expect(blend(from, to, 0).eye.y).toBeCloseTo(from.eye.y, 9);
        expect(blend(from, to, 1).eye.y).toBeCloseTo(to.eye.y, 9);
    });
});
