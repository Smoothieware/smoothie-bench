// Plan 07 S7.13 signals and camera outlines.
import { describe, expect, it } from 'vitest';
import type { CameraDefinition, Snapshot } from '@shared-types/generated';
import { signal_changes } from '../format/signal_changes';
import { frustum_segments } from '../three/view_tools';

const snapshot = (triggered: boolean, is_on: boolean): Snapshot => ({ sim_time_us: 1_500_000, machine: {
    endstops: [{ id: 'x_min', triggered }], probes: [], peripherals: [{ peripheral_id: 'spindle', is_on }],
} } as unknown as Snapshot);

describe('signals and camera outlines', () => {
    it('lists what switched between snapshots', () => {
        expect(signal_changes(snapshot(false, false), snapshot(true, true))).toEqual(['1.500 s: endstop x_min triggered', '1.500 s: spindle turned on']);
        expect(signal_changes(snapshot(true, true), snapshot(true, true))).toEqual([]);
    });

    it('outlines a placed camera and refuses a moving one', () => {
        const camera = { mount: { kind: 'world', position_mm: [0, 0, 100], look_at_mm: [0, 0, 0], up: [0, 1, 0] },
            lens: { kind: 'pinhole', fov_vertical_deg: 90 }, image: { width: 200, height: 100 } } as unknown as CameraDefinition;
        const points = frustum_segments(camera)!;
        expect(points).toHaveLength(16);
        expect(points[1]!.toArray().map(Math.round)).toEqual([-300, -150, -50]);
        expect(frustum_segments({ ...camera, mount: { kind: 'link', link: 'x' } } as unknown as CameraDefinition)).toBeNull();
    });
});
