import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp } from 'vue';
import type { Snapshot } from '@shared-types/generated';
import { HOLD_MS } from '../sound/machine_sounds';
import { provide_room_telemetry } from '../workshop/room_telemetry';

describe('room telemetry sound', () => {
    beforeEach(() => { vi.useFakeTimers({ toFake: ['performance'] }); });
    afterEach(() => { vi.useRealTimers(); });

    const snapshot = (sim_time_us: number, steps: number, is_paused = false): Snapshot => ({
        sim_time_us, generation: 1, session: { state: 'running', is_paused }, flow: { flow: { state: 'running' } },
        machine: { axes: [], peripherals: [], frame_impact_us: null, actuators: [{ board_id: 'b', actuator: 0, steps, position: 0, forward_total: steps, backward_total: 0 }] },
    }) as unknown as Snapshot;

    it('holds a motor while the machine clock stands still for a moment, then lets it go', () => {
        let telemetry!: ReturnType<typeof provide_room_telemetry>;
        createApp({ setup: () => { telemetry = provide_room_telemetry(); return () => null; } }).mount(document.createElement('div'));
        const sessions = new Map([['mill', 's']]);
        const read = (value: Snapshot): string[] => { telemetry.record('mill', { session: 's', snapshot: value }); return (telemetry.live(sessions, performance.now()).readings.get('mill') ?? []).map(loop => loop.id); };
        expect(read(snapshot(0, 0))).toEqual([]);
        expect(read(snapshot(250_000, 2000))).toEqual(['mill:motor-b:0']);
        vi.advanceTimersByTime(HOLD_MS - 100);
        expect(read(snapshot(250_000, 2000))).toEqual(['mill:motor-b:0']);
        expect(read(snapshot(250_000, 2000, true))).toEqual([]);
        vi.advanceTimersByTime(200);
        expect(read(snapshot(250_000, 2000))).toEqual([]);
    });
});
