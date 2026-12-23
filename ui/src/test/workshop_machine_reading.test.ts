import { describe, expect, it } from 'vitest';

import type { Snapshot } from '@shared-types/generated';
import {
    MOTION_QUIET_MS, OBSERVATION_LIFETIME_MS, reduce_machine_reading, type ItemFacts, type ReadingInput, type ReadingMemory,
} from '../workshop/machine_reading';
import { parse_report } from '../workshop/status_report';

const binding = { item_id: 'mill', board_id: 'board0', session_id: 's1' };
const powered: ItemFacts = { is_powered: true, is_power_requested: true, caution: null };

function snapshot(options: { id?: number; state?: string; paused?: boolean; joints?: number[]; sim_us?: number; rpm?: number; generation?: number; epoch?: number } = {}): Snapshot {
    return {
        snapshot_id: options.id ?? 1, generation: options.generation ?? 1, machine_id: 'm',
        session: { state: options.state ?? 'running', is_paused: options.paused ?? false, hold_causes: [] },
        machine: {
            epoch: options.epoch ?? 1, sim_time_us: options.sim_us ?? 1000, joint_values: options.joints ?? [0, 0, 0], axes: [], actuators: [],
            peripherals: options.rpm === undefined ? [] : [{ peripheral_id: 'spindle', kind: 'spindle', is_on: false, value: options.rpm, detail: '' }],
        },
    } as unknown as Snapshot;
}

function status(text: string, arrived_ms: number, generation = 1) {
    const report = parse_report(text);
    if (report === null) throw new Error('bad fixture');
    return { report, arrived_ms, board_id: 'board0', generation };
}

function evaluate(partial: Partial<ReadingInput>) {
    return reduce_machine_reading({ binding, item: powered, snapshot: null, status: null, now_ms: 1000, memory: null, ...partial });
}

describe('machine reading priority', () => {
    it('shows off first, even with fresh data', () => {
        const reading = evaluate({ item: { ...powered, is_powered: false, is_power_requested: false }, snapshot: { snapshot: snapshot(), arrived_ms: 1000 } });
        expect(reading).toMatchObject({ phase: 'off', label: 'Off' });
    });
    it('shows a fault with the actual reason over running', () => {
        const reading = evaluate({ snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, status: status('<Alarm|MPos:0,0,0>', 1000) });
        expect(reading).toMatchObject({ phase: 'fault', label: 'Fault', detail: 'Alarm' });
    });
    it('shows starting when power is requested and no snapshot has arrived', () => {
        expect(evaluate({}).phase).toBe('starting');
        expect(evaluate({ snapshot: { snapshot: snapshot({ state: 'board_restarting' }), arrived_ms: 1000 } })).toMatchObject({ phase: 'starting', label: 'Reconnecting' });
    });
    it('returns to ready after a hold but keeps an unrelated caution', () => {
        const sample = snapshot();
        const warning = { code: 'FLOW_HELD', severity: 'caution', message: 'Hold', is_unsupported_notice: false } as Snapshot['warnings'][number];
        sample.warnings = [warning];
        const fresh = { snapshot: sample, arrived_ms: 1000 };
        expect(evaluate({ snapshot: fresh }).phase).toBe('ready');
        warning.code = 'FLOW_HELD_REPEATED';
        expect(evaluate({ snapshot: fresh }).phase).toBe('caution');
        warning.is_unsupported_notice = true;
        expect(evaluate({ snapshot: fresh }).phase).toBe('ready');
    });
    it('never shows a stale green', () => {
        const old = { snapshot: snapshot(), arrived_ms: 1000 - OBSERVATION_LIFETIME_MS - 1 };
        expect(evaluate({ snapshot: old })).toMatchObject({ phase: 'no_data', label: 'No live data', is_snapshot_fresh: false });
    });
    it('distinguishes paused from waiting', () => {
        expect(evaluate({ snapshot: { snapshot: snapshot({ paused: true }), arrived_ms: 1000 } }).phase).toBe('paused');
        expect(evaluate({ snapshot: { snapshot: snapshot({ state: 'held' }), arrived_ms: 1000 } }).phase).toBe('waiting');
        expect(evaluate({ snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, status: status('<Hold|MPos:0,0,0>', 1000) }).phase).toBe('paused');
    });
    it('shows caution, but only for a real item caution', () => {
        const fresh = { snapshot: snapshot(), arrived_ms: 1000 };
        expect(evaluate({ snapshot: fresh, item: { ...powered, caution: 'Door open' } })).toMatchObject({ phase: 'caution', detail: 'Door open' });
        expect(evaluate({ snapshot: fresh }).phase).toBe('ready');
    });
    it('idle firmware in a running session reads Ready', () => {
        expect(evaluate({ snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, status: status('<Idle|MPos:0,0,0|F:1200,100>', 1000) }).phase).toBe('ready');
    });
});

describe('motion detection', () => {
    it('reports running for joint change over positive simulated time and holds for the quiet window', () => {
        const first = evaluate({ snapshot: { snapshot: snapshot({ id: 1, sim_us: 1000 }), arrived_ms: 1000 } });
        const moved = evaluate({ snapshot: { snapshot: snapshot({ id: 2, sim_us: 2000, joints: [1, 0, 0] }), arrived_ms: 1050 }, now_ms: 1050, memory: first.memory });
        expect(moved).toMatchObject({ phase: 'running', is_moving: true });
        const still = evaluate({ snapshot: { snapshot: snapshot({ id: 3, sim_us: 3000, joints: [1, 0, 0] }), arrived_ms: 1100 }, now_ms: 1100, memory: moved.memory });
        expect(still.phase).toBe('running');
        const quiet = evaluate({ snapshot: { snapshot: snapshot({ id: 4, sim_us: 4000, joints: [1, 0, 0] }), arrived_ms: 1050 + MOTION_QUIET_MS + 10 }, now_ms: 1050 + MOTION_QUIET_MS + 10, memory: still.memory });
        expect(quiet.phase).toBe('ready');
    });
    it('treats a coasting spindle as running and exposes the actual speed', () => {
        const reading = evaluate({ snapshot: { snapshot: snapshot({ rpm: 420 }), arrived_ms: 1000 } });
        expect(reading).toMatchObject({ phase: 'running', spindle_rpm: { spindle: 420 } });
    });
    it('ignores an older snapshot and a joint change over no simulated time', () => {
        const first = evaluate({ snapshot: { snapshot: snapshot({ id: 5, sim_us: 1000 }), arrived_ms: 1000 } });
        const late = evaluate({ snapshot: { snapshot: snapshot({ id: 4, sim_us: 900, joints: [9, 9, 9] }), arrived_ms: 1000 }, memory: first.memory });
        expect(late.is_moving).toBe(false);
        const frozen = evaluate({ snapshot: { snapshot: snapshot({ id: 6, sim_us: 1000, joints: [9, 9, 9] }), arrived_ms: 1000 }, memory: first.memory });
        expect(frozen.is_moving).toBe(false);
    });
    it('discards motion deltas when the machine epoch changes', () => {
        const first = evaluate({ snapshot: { snapshot: snapshot({ id: 1, sim_us: 1000 }), arrived_ms: 1000 } });
        const next = evaluate({ snapshot: { snapshot: snapshot({ id: 2, sim_us: 2000, joints: [5, 0, 0], epoch: 2 }), arrived_ms: 1000 }, memory: first.memory });
        expect(next.is_moving).toBe(false);
    });
});

describe('firmware status binding', () => {
    it('ignores a status from another board or generation', () => {
        const fresh = { snapshot: snapshot(), arrived_ms: 1000 };
        const other = { ...status('<Alarm|MPos:0,0,0>', 1000), board_id: 'board9' };
        expect(evaluate({ snapshot: fresh, status: other }).phase).toBe('ready');
        expect(evaluate({ snapshot: fresh, status: status('<Alarm|MPos:0,0,0>', 1000, 7) }).phase).toBe('ready');
    });
    it('keeps the last alarm visible as lost connection once data expires, and drops it on a new binding', () => {
        const alarm = evaluate({ snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, status: status('<Alarm|MPos:0,0,0>', 1000) });
        const lost = evaluate({ snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, now_ms: 1000 + OBSERVATION_LIFETIME_MS + 5, memory: alarm.memory });
        expect(lost).toMatchObject({ phase: 'no_data', detail: 'Last alarm · connection lost' });
        const rebound = evaluate({ binding: { ...binding, session_id: 's2' }, snapshot: { snapshot: snapshot(), arrived_ms: 1000 }, now_ms: 1000 + OBSERVATION_LIFETIME_MS + 5, memory: alarm.memory });
        expect(rebound.detail).toBeNull();
    });
});

describe('control capability', () => {
    it('offers the feed dial only with a fresh status carrying an override, and never a spindle override', () => {
        const fresh = { snapshot: snapshot(), arrived_ms: 1000 };
        const ready = evaluate({ snapshot: fresh, status: status('<Idle|MPos:0,0,0|F:1200,85>', 1000) });
        expect(ready.feed_override).toMatchObject({ is_available: true, percent: 85 });
        expect(ready.spindle_override.is_available).toBe(false);
        expect(evaluate({ snapshot: fresh }).feed_override).toMatchObject({ is_available: false, reason: 'No fresh status from the board' });
        const malformed = evaluate({ snapshot: fresh, status: status('<Idle|MPos:0,0,0|F:600,,85>', 1000) });
        expect(malformed.feed_override).toMatchObject({ is_available: false, percent: null });
    });
});

export type { ReadingMemory };

describe('session observations', () => {
    it('retires old alarm reports, ignores duplicate snapshots and keeps the original arrival time', async () => {
        const { MachineReadings } = await import('../workshop/machine_readings');
        let now = 0;
        const readings = new MachineReadings(() => now);
        readings.observe_snapshot('mill', 's1', snapshot({ id: 8, rpm: 600 }));
        readings.observe_status({ board_id: 'board0', session_id: 's1', report: status('<Alarm|F:200,85>', 0).report });
        expect(readings.evaluate('mill', binding, powered).phase).toBe('fault');
        now = 2010;
        readings.observe_snapshot('mill', 's1', snapshot({ id: 8, rpm: 0 }));
        expect(readings.evaluate('mill', binding, powered).phase).toBe('no_data');
        readings.drop('mill');
        readings.observe_snapshot('mill', 's1', snapshot({ rpm: 0 }));
        const reading = readings.evaluate('mill', binding, powered);
        expect(reading.phase).toBe('ready');
        expect(reading.peripherals.get('spindle')?.value).toBe(0);
        expect(reading.is_status_fresh).toBe(false);
    });
});
