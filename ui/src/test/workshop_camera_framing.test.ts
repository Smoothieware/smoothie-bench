// Plan 23 test row 111: what a focus level frames stays on screen at 4:3, 16:9, 21:9 and a narrow window.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { pose_for } from '../three/workshop/camera_levels';
import { wall_top_y } from '../three/workshop/workshop_layout';
import type { BenchFrame, Vec3 } from '../three/workshop/workshop_layout';
import { WORKSHOP_TUNING } from '../workshop/tuning';
import type { FocusLevel } from '../workshop/tuning';

const bench = (left_x: number): BenchFrame => ({ slot_id: 's', left_x, width: 1.6, depth: 0.8, height: 0.9, wall_columns: 12, wall_rows: 6, drawer_count: 4, drawer_inner_mm: [], leg_m: 0 });
const ROW = [bench(-1.7), bench(0.1)];

function subject(level: FocusLevel, frame: BenchFrame): Vec3[] {
    const xs = [frame.left_x, frame.left_x + frame.width];
    const corners = (x: readonly number[], y: readonly number[], z: number) => x.flatMap(a => y.map(b => ({ x: a, y: b, z })));
    if (level === 'surface') return [...corners(xs, [frame.height], -frame.depth / 2), ...corners(xs, [frame.height], frame.depth / 2)];
    if (level === 'wall') {
        const half = (frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m) / 2;
        const middle = frame.left_x + frame.width / 2;
        return corners([middle - half, middle + half], [wall_top_y(frame), wall_top_y(frame) - frame.wall_rows * WORKSHOP_TUNING.wall_pitch_m], -frame.depth / 2);
    }
    const all = level === 'row' ? [Math.min(...ROW.map(b => b.left_x)), Math.max(...ROW.map(b => b.left_x + b.width))] : xs;
    return corners(all, [frame.height, wall_top_y(frame)], -frame.depth / 2);
}

describe('workshop camera framing', () => {
    for (const aspect of [4 / 3, 16 / 9, 21 / 9, 0.6]) {
        for (const level of ['surface', 'wall', 'overview', 'row'] as const) {
            it(`keeps the ${level} view on screen at ${aspect.toFixed(2)}`, () => {
                const frame = ROW[1] as BenchFrame;
                const pose = pose_for(level, frame, 40, aspect, ROW);
                const camera = new THREE.PerspectiveCamera(40, aspect, 0.05, 80);
                camera.position.set(pose.eye.x, pose.eye.y, pose.eye.z);
                camera.lookAt(pose.target.x, pose.target.y, pose.target.z);
                camera.updateMatrixWorld();
                for (const point of subject(level, frame)) {
                    const seen = new THREE.Vector3(point.x, point.y, point.z).project(camera);
                    expect(Math.max(Math.abs(seen.x), Math.abs(seen.y))).toBeLessThanOrEqual(1);
                    expect(seen.z).toBeLessThan(1);
                }
            });
        }
    }
});
