import { Group, PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it, vi } from 'vitest';
import { WorkLights } from '../three/workshop/work_lights';

describe('machine work lights', () => {
    it('reuses settled shadows on camera motion and resamples after moving the bed', () => {
        const group = new Group();
        const frame = new Group();
        group.add(frame);
        const boxes = vi.fn(() => []);
        const lights = new WorkLights({
            workshop: () => 'work-light-camera-test', group: () => group, frame: () => frame,
            bed: () => ({ x: 0, y: 0, z: 0, half_x_m: 0.1, half_z_m: 0.12, turn: 0 }),
            boxes, wake: () => undefined,
        });
        const camera = new PerspectiveCamera();
        try {
            lights.set('mill', true);
            lights.step(0, ['mill'], 'mill', camera, false);
            lights.step(160, ['mill'], 'mill', camera, false);
            expect(boxes).toHaveBeenCalledTimes(2);
            camera.position.x = 2;
            expect(lights.step(240, ['mill'], 'mill', camera, false)).toBe(false);
            expect(boxes).toHaveBeenCalledTimes(2);
            frame.position.x = 0.05;
            lights.step(320, ['mill'], 'mill', camera, true);
            expect(boxes).toHaveBeenCalledTimes(3);
        } finally {
            lights.dispose();
        }
    });

    it('binds to the moving bed and respects power even with a persisted preference', () => {
        const group = new Group();
        const frame = new Group();
        group.add(frame);
        const lights = new WorkLights({
            workshop: () => 'work-light-test', group: () => group, frame: () => frame,
            bed: () => ({ x: 0, y: 0, z: 0, half_x_m: 0.1, half_z_m: 0.12, turn: 0 }),
            boxes: () => [], wake: () => undefined,
        });
        const camera = new PerspectiveCamera();
        lights.set('mill', true);
        lights.step(0, [], null, camera);
        expect(frame.children).toHaveLength(0);
        expect(lights.step(80, ['mill'], 'mill', camera)).toBe(true);
        const pool = frame.children[0]!;
        const before = pool.getWorldPosition(new Vector3());
        frame.position.x = 0.02;
        expect(pool.getWorldPosition(new Vector3()).x - before.x).toBeCloseTo(0.02);
        lights.set('mill', false);
        expect(pool.visible).toBe(false);
        expect(frame.children).toHaveLength(0);
        lights.step(160, [], null, camera);
        expect(frame.children).toHaveLength(0);
        lights.dispose();
    });
});
