import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import { LAMP_MODELS, apply_pose, build_lamp, cutoff_of, lamp_model_of, lamp_source } from '../three/workshop/task_lamp';
import { REST_POSE, aim_at, forward, head_world, solve_plane, solve_world, turn_joint } from '../three/workshop/task_lamp_pose';
import { is_blocked, trace_desk } from '../three/workshop/task_lamp_light';
import { relight_lamp } from '../three/workshop/task_lamp_hand';
import { LampLightCache } from '../three/workshop/lamp_light_cache';
import { IdleWork, type IdleBudget } from '../three/workshop/idle_work';

const SPEC = LAMP_MODELS[0]!.spec;

describe('lamp kinematics', () => {
    it('reaches any point inside the arms\' range exactly, for every model', () => {
        for (const model of LAMP_MODELS) {
            const spec = model.spec;
            const want = { u: (spec.lower_m + spec.upper_m) * 0.55, v: spec.lower_m * 0.4 + 0.12 };
            const pose = solve_plane(spec, want, REST_POSE);
            const got = forward(spec, pose).head;
            expect(Math.hypot(got.u - want.u, got.v - want.v), model.id).toBeLessThan(1e-6);
        }
    });
    it('stops at the arms\' full stretch toward a far point, never past it', () => {
        const pose = solve_plane(SPEC, { u: 5, v: 0.3 }, REST_POSE);
        const got = forward(SPEC, pose).head;
        expect(Math.hypot(got.u, got.v)).toBeLessThanOrEqual(SPEC.lower_m + SPEC.upper_m);
        expect(got.u).toBeGreaterThan(0.5);
    });
    it('keeps the elbow above the desk, the arms unfolded and the shade off the desk', () => {
        for (const v of [-0.5, 0, 0.1, 0.4]) {
            for (const u of [0, 0.05, 0.3, 0.55]) {
                const pose = solve_plane(SPEC, { u, v }, REST_POSE);
                const joints = forward(SPEC, pose);
                expect(joints.elbow.v + SPEC.shoulder_m).toBeGreaterThan(0);
                expect(joints.head.v + SPEC.shoulder_m).toBeGreaterThanOrEqual(SPEC.min_head_m - 1e-9);
                expect(pose.shoulder - pose.elbow).toBeLessThanOrEqual(Math.PI - SPEC.min_elbow + 1e-9);
                expect(pose.elbow).toBeLessThanOrEqual(pose.shoulder + 1e-9);
            }
        }
    });
    it('turns the arm plane toward a world point and keeps the shade tilt', () => {
        const base: [number, number, number] = [0, SPEC.shoulder_m, 0];
        const pose = solve_world(SPEC, base, [0.3, 0.3, 0.0], REST_POSE);
        const head = head_world(SPEC, base, pose);
        expect(head[0]).toBeCloseTo(0.3, 5);
        expect(head[2]).toBeCloseTo(0, 5);
        expect(pose.tilt).toBe(REST_POSE.tilt);
    });
    it('aims the shade at a point of the desk', () => {
        const base: [number, number, number] = [0, SPEC.shoulder_m, 0];
        const pose = aim_at(SPEC, base, REST_POSE, [0.4, 0, 0.4]);
        expect(pose.tilt).toBeLessThan(0);
        expect(pose.yaw).toBe(REST_POSE.yaw);
    });
});

describe('lamp models', () => {
    it('are found by catalogue id and nothing else', () => {
        expect(lamp_model_of('desk_lamp_gooseneck_lamp')?.head).toBe('dome');
        expect(lamp_model_of('decoration_stool')).toBeNull();
        expect(lamp_model_of('decoration_task_lamp')?.id).toBe('desk_lamp_swing_arm_lamp');
        expect(lamp_model_of('solder_gear_magnifier_lamp')?.id).toBe('desk_lamp_magnifier_lamp');
        expect(new Set(LAMP_MODELS.map(model => model.id)).size).toBe(LAMP_MODELS.length);
    });
    it('put the bulb where the posed head says, with the axis a unit vector', () => {
        for (const model of LAMP_MODELS) {
            const rig = build_lamp(model);
            const { bulb, axis } = lamp_source(rig);
            expect(axis.length()).toBeCloseTo(1, 6);
            const head = head_world(model.spec, [0, model.spec.shoulder_m, 0], rig.pose);
            expect(bulb.distanceTo(new THREE.Vector3(...head))).toBeCloseTo(model.bulb_x, 5);
            expect(cutoff_of(model)).toBeGreaterThan(0.3);
        }
    });
    it('redraw the gooseneck tube when posed, and only that', () => {
        const goose = build_lamp(lamp_model_of('desk_lamp_gooseneck_lamp')!);
        const before = goose.neck!.geometry.getAttribute('position').array.slice(0, 12).join();
        apply_pose(goose, { ...goose.pose, shoulder: 1.3, elbow: 0.2 });
        expect(goose.neck!.geometry.getAttribute('position').array.slice(0, 12).join()).not.toBe(before);
        expect(build_lamp(lamp_model_of('desk_lamp_swing_arm_lamp')!).neck).toBeNull();
    });
});

describe('lamp light', () => {
    it('refines after quiet time and cancels both lights when the lamp leaves the desk', () => {
        vi.useFakeTimers();
        const callbacks: ((budget: IdleBudget) => void)[] = [];
        const idle = new IdleWork(callback => callbacks.push(callback), () => undefined);
        const lighting = { idle, cache: new LampLightCache(), wake: vi.fn() };
        const room = new THREE.Group();
        const group = new THREE.Group();
        group.userData.item_id = 'swing';
        const groups = new Map([['swing', group]]);
        const rig = build_lamp(LAMP_MODELS[0]!);
        group.add(rig.root);
        room.add(group);
        const desk = { slot_id: 'a', left_x: -1, width: 2, depth: 1, height: 0.9,
            wall_columns: 75, wall_rows: 50, leg_m: 0, drawer_count: 0, drawer_inner_mm: [] };
        const relight = (): void => relight_lamp(group, rig, room, groups, [desk], true, lighting);
        try {
            group.position.y = desk.height;
            relight();
            expect(rig.light?.visible).toBe(true);
            expect(rig.pool?.visible).toBe(true);
            vi.advanceTimersByTime(119);
            expect(callbacks).toHaveLength(0);
            group.position.y -= 0.2;
            relight();
            expect(rig.light?.visible).toBe(false);
            expect(rig.pool?.visible).toBe(false);
            vi.advanceTimersByTime(120);
            expect(callbacks).toHaveLength(0);
            group.position.y = desk.height;
            relight();
            vi.advanceTimersByTime(120);
            callbacks.shift()!({ timeRemaining: () => 10 });
            expect(lighting.wake).toHaveBeenCalledTimes(1);
            expect(rig.light?.visible).toBe(true);
            expect(rig.pool?.visible).toBe(true);
        } finally {
            idle.dispose();
            vi.useRealTimers();
        }
    });

    const desk = { x0: -0.5, x1: 0.5, z0: -0.5, z1: 0.5, y: 0 };
    const source = { bulb: new THREE.Vector3(0, 0.4, 0), axis: new THREE.Vector3(0, -1, 0), cutoff: 0.75, radius: 0.02 };
    const at = (grid: Float32Array, nx: number, ny: number, x: number, z: number): number =>
        grid[Math.min(ny - 1, Math.floor((0.5 - z) * ny)) * nx + Math.min(nx - 1, Math.floor((x + 0.5) * nx))]!;
    it('is brightest under the bulb, dimmer farther out and dark outside the shade\'s cone', () => {
        const grid = trace_desk(source, desk, [], 50, 50);
        expect(at(grid, 50, 50, 0, 0)).toBeGreaterThan(at(grid, 50, 50, 0.2, 0));
        expect(at(grid, 50, 50, 0.2, 0)).toBeGreaterThan(0);
        expect(at(grid, 50, 50, 0.45, 0)).toBe(0); // 0.45 / 0.4: 48 degrees, past the 43 degree cone.
    });
    it('is stopped by a box standing between the bulb and the desk', () => {
        const wall = new THREE.Box3(new THREE.Vector3(-0.05, 0, -0.05), new THREE.Vector3(0.05, 0.3, 0.05));
        const grid = trace_desk(source, desk, [wall], 50, 50);
        expect(at(grid, 50, 50, 0.0, 0.0)).toBe(0);
        expect(at(grid, 50, 50, 0.2, 0.2)).toBeGreaterThan(0);
        expect(is_blocked(new THREE.Vector3(0, 0.4, 0), new THREE.Vector3(0, 0, 0), [wall])).toBe(true);
        expect(is_blocked(new THREE.Vector3(0, 0.4, 0), new THREE.Vector3(0.4, 0, 0), [wall])).toBe(false);
    });
    it('follows the lamp: aiming the axis elsewhere moves the brightest spot', () => {
        const tilted = { ...source, bulb: new THREE.Vector3(-0.1, 0.4, 0), axis: new THREE.Vector3(0.6, -0.8, 0) };
        const grid = trace_desk(tilted, desk, [], 50, 50);
        // The axis meets the desk at x = 0.2; the mirror point about the bulb is as far and as steep, but outside the cone.
        expect(at(grid, 50, 50, 0.2, 0)).toBeGreaterThan(at(grid, 50, 50, -0.4, 0));
    });
});

describe('turning one joint at a time', () => {
    const spec = LAMP_MODELS[0]!.spec;
    const pose = { yaw: 0.9, shoulder: 1.1, elbow: 0.25, tilt: -0.9 };
    it('swings the base without touching the arms or shade', () => {
        expect(turn_joint(spec, pose, 'yaw', -2)).toEqual({ ...pose, yaw: -2 });
    });
    it('turns the lower arm with the upper arm, keeping the bend and the shade aim', () => {
        const next = turn_joint(spec, pose, 'shoulder', 1.3);
        expect(next.shoulder).toBeCloseTo(1.3);
        expect(next.elbow - next.shoulder).toBeCloseTo(pose.elbow - pose.shoulder);
        expect(next.tilt).toBe(pose.tilt);
    });
    it('keeps the elbow inside its limits and the shade above the desk', () => {
        expect(turn_joint(spec, pose, 'elbow', 3).elbow).toBeCloseTo(pose.shoulder);
        expect(turn_joint(spec, pose, 'elbow', -3)).toEqual(pose); // would sink the shade into the desk
        expect(turn_joint(spec, { ...pose, shoulder: 0.2, elbow: 0.2 }, 'shoulder', 0.1).shoulder).toBeCloseTo((8 * Math.PI) / 180);
    });
    it('tilts the shade within a half turn', () => {
        expect(turn_joint(spec, pose, 'tilt', 3).tilt).toBeCloseTo(Math.PI * 0.49);
    });
});
