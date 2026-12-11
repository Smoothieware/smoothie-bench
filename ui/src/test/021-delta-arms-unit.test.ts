// External
import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';

// Ours
import type { KinematicsDefinition } from '@shared-types/generated';
import { delta_rods } from '../three/delta_arms';

const linear: KinematicsDefinition = {
    type: 'delta', arm_length: 250, tower_radius: 120, tower_radius_trim: [0, 0, 0], tower_angle_trim_deg: [0, 0, 0],
    carriage_height_offset: [0, 0, 0], print_radius: 90, effector_offset: [0, 0],
};
const rotary: KinematicsDefinition = {
    type: 'rotary_delta', delta_e: 131.636, delta_f: 190.526, delta_re: 270, delta_rf: 90, delta_z_offset: 290.7,
    delta_ee_offs: 15, tool_offset: 30.5, mirror_xy: true, min_angle_deg: -45, max_angle_deg: 70,
};

describe('delta arm placement', () => {
    it('should join each tower carriage to the effector with the arm length', () => {
        const effector = new Vector3(30, -20, 100);
        const rods = delta_rods(linear, effector);
        expect(rods).toHaveLength(3);
        for (const rod of rods) {
            expect(rod.from.distanceTo(rod.to)).toBeCloseTo(250, 9);
            expect(rod.to.distanceTo(effector)).toBeCloseTo(0, 9);
            expect(Math.hypot(rod.from.x, rod.from.y)).toBeCloseTo(120, 9);
            expect(rod.from.z).toBeGreaterThan(effector.z);
        }
        // The firmware homes this geometry with the centred carriages 219.317 mm above the effector.
        expect(delta_rods(linear, new Vector3())[0]?.from.z).toBeCloseTo(Math.sqrt(250 ** 2 - 120 ** 2), 9);
    });

    it('should leave out an arm that cannot reach', () => {
        expect(delta_rods(linear, new Vector3(0, -200, 0)).length).toBeLessThan(3);
    });

    it('should place rotary delta elbows at both arm lengths, matching the solver', () => {
        // bench_machine's forward solution for arm angles 10, 20 and 30 degrees.
        const effector = new Vector3(-24.573789984917465, 41.060781808829056, -31.4390375985501);
        const rods = delta_rods(rotary, effector);
        // Absolute heights: shoulders at delta_z_offset, wrists 45.5 mm (tool and effector offsets) above the tip.
        for (const index of [0, 2, 4]) {
            expect(rods[index]?.from.z).toBeCloseTo(290.7, 9);
            expect(rods[index + 1]?.to.z).toBeCloseTo(effector.z + 45.5, 9);
        }
        expect(rods).toHaveLength(6);
        [10, 20, 30].forEach((degrees, arm) => {
            const upper = rods[2 * arm];
            const fore = rods[2 * arm + 1];
            expect(upper?.from.distanceTo(upper.to)).toBeCloseTo(90, 6);
            expect(fore?.from.distanceTo(fore.to)).toBeCloseTo(270, 6);
            expect(fore?.from.distanceTo(upper?.to as Vector3)).toBeCloseTo(0, 9);
            const drop = (upper?.from.z ?? 0) - (upper?.to.z ?? 0);
            expect((Math.asin(drop / 90) * 180) / Math.PI).toBeCloseTo(degrees, 6);
        });
    });
});
