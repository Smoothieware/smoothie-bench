// External
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import type { SessionView, Topic } from '@shared-types/generated';
import {
    format_axis_positions,
    format_mm,
    format_point,
    format_rpm,
    format_sim_time,
    format_state,
    format_temperature,
} from '../format/format';
import type { Services } from '../services';
import type { WorkpieceService } from '../services/WorkpieceService';
import type { ApiService } from '../services/ApiService';
import { ResolutionService } from '../services/ResolutionService';
import { fail, ok } from '../services/result';
import type { ConnectionState, TopicHandlers, WebSocketService } from '../services/WebSocketService';
import { use_machine_store } from '../stores/machine';
import { use_session_store } from '../stores/session';
import { MILL_DEFINITION, make_snapshot } from './fixtures';

describe('format', () => {
    it('should format lengths, points and axis lines with three decimals', () => {
        expect(format_mm(12.5)).toBe('12.500');
        expect(format_mm(null)).toBe('—');
        expect(format_mm(Number.NaN)).toBe('—');
        expect(format_point([10, 0, -45])).toBe('X 10.000 Y 0.000 Z -45.000');
        expect(format_point([1, 2])).toBe('—');
        expect(format_axis_positions(make_snapshot({ xyz: [10, 20, -5] }).machine!.axes)).toBe('X 10.000  Y 20.000  Z -5.000');
    });

    it('should format rpm, temperature, simulated time and states', () => {
        expect(format_rpm(12000)).toBe('12 000 rpm');
        expect(format_rpm(999.6)).toBe('1 000 rpm');
        expect(format_rpm(0)).toBe('0 rpm');
        expect(format_temperature(215.25)).toBe('215.3 °C');
        expect(format_sim_time(3_723_004_000)).toBe('01:02:03.004');
        expect(format_sim_time(-1)).toBe('—');
        expect(format_state('waiting_for_board')).toBe('waiting for board');
        expect(format_state(null)).toBe('—');
    });
});

describe('machine store', () => {
    beforeEach(() => setActivePinia(createPinia()));

    it('should expose computed views of the latest snapshot', () => {
        const store = use_machine_store();
        expect(store.axis_positions_text).toBe('');
        expect(store.tool_position_text).toBe('—');
        store.set_definition(MILL_DEFINITION);
        expect(store.apply_snapshot(make_snapshot({ snapshot_id: 3, xyz: [10, 20, -5] }), 50)).toBe(true);
        expect(store.axis_positions_text).toBe('X 10.000  Y 20.000  Z -5.000');
        expect(store.tool_position_text).toBe('X 10.000 Y 0.000 Z -45.000');
        expect(store.joint_values).toEqual([20, 10, -5]);
        expect(store.joint_kinds).toEqual(['prismatic', 'prismatic', 'prismatic']);
        expect(store.spindle_views.map(p => p.value)).toEqual([12000]);
        expect(store.heater_views.map(p => p.peripheral_id)).toEqual(['hotend']);
        expect(store.lamps).toEqual([
            { id: 'x_min', kind: 'endstop', is_triggered: true },
            { id: 'y_min', kind: 'endstop', is_triggered: false },
            { id: 'probe', kind: 'probe', is_triggered: false },
        ]);
        expect(store.are_all_homed).toBe(false);
        expect(store.received_ms).toBe(50);
    });

    it('should ignore an older snapshot of the same generation', () => {
        const store = use_machine_store();
        store.apply_snapshot(make_snapshot({ snapshot_id: 5 }), 1);
        expect(store.apply_snapshot(make_snapshot({ snapshot_id: 4 }), 2)).toBe(false);
        expect(store.snapshot_id).toBe(5);
        expect(store.apply_snapshot({ ...make_snapshot({ snapshot_id: 1 }), generation: 2 }, 3)).toBe(true);
        expect(store.snapshot_id).toBe(1);
    });

    it('coalesces panel telemetry while keeping the newest viewport snapshot and session transitions', async () => {
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
        try {
            const store = use_machine_store();
            store.apply_snapshot(make_snapshot({ snapshot_id: 1 }), performance.now());
            await vi.advanceTimersByTimeAsync(30);
            store.apply_snapshot(make_snapshot({ snapshot_id: 2 }), performance.now());
            await vi.advanceTimersByTimeAsync(30);
            store.apply_snapshot(make_snapshot({ snapshot_id: 3 }), performance.now());
            expect(store.snapshot_id).toBe(3);
            expect(store.readout_snapshot?.snapshot_id).toBe(1);
            await vi.advanceTimersByTimeAsync(40);
            expect(store.readout_snapshot?.snapshot_id).toBe(3);

            store.apply_snapshot(make_snapshot({ snapshot_id: 4 }), performance.now());
            store.apply_snapshot(make_snapshot({ snapshot_id: 5 }), performance.now(), true);
            expect(store.readout_snapshot?.snapshot_id).toBe(5);
            store.apply_snapshot(make_snapshot({ snapshot_id: 6 }), performance.now());
            store.clear();
            await vi.advanceTimersByTimeAsync(100);
            expect(store.readout_snapshot).toBeNull();
        } finally {
            vi.useRealTimers();
        }
    });
});

/** SYNTHETIC session list entry. */
const SESSION = { id: 'live_mill_3axis_300', machine_id: 'mill_3axis_300', state: 'running' } as unknown as SessionView;

/** Fake services: scripted API answers and a WebSocket that records subscriptions. */
function fake_services(sessions: SessionView[]): { services: Services; handlers: TopicHandlers[]; topics: Topic[]; calls: string[] } {
    const handlers: TopicHandlers[] = [];
    const topics: Topic[] = [];
    const calls: string[] = [];
    const listeners = new Set<(state: ConnectionState) => void>();
    const emit_state = (state: ConnectionState): void => listeners.forEach(callback => callback(state));
    const api = {
        list_sessions: () => Promise.resolve(ok({ items: sessions, next_cursor: null })),
        get_session_definition: () => Promise.resolve(ok(MILL_DEFINITION)),
        get_state: () => Promise.resolve(fail({ code: 'simulator_unavailable', message: 'no snapshot yet', is_retryable: true, http_status: 503 })),
        set_playback: (id: string, request: { is_paused: boolean | null }) => {
            calls.push(`playback ${id} ${String(request.is_paused)}`);
            return Promise.resolve(ok({ mode: 'live', is_paused: true, speed: 1, speed_capped: false, sim_time_us: 0 }));
        },
        reset: (id: string) => {
            calls.push(`reset ${id}`);
            return Promise.resolve(fail({ code: 'session_state_conflict', message: 'busy', is_retryable: false, http_status: 409 }));
        },
    } as unknown as ApiService;
    const ws = {
        connection_state: 'idle',
        on_state: (callback: (state: ConnectionState) => void) => { listeners.add(callback); return () => { listeners.delete(callback); }; },
        connect: () => emit_state('connecting'),
        disconnect: () => emit_state('closed'),
        subscribe: (topic: Topic, value: TopicHandlers) => { topics.push(topic); handlers.push(value); return () => undefined; },
    } as unknown as WebSocketService;
    const workpieces = { materials: () => Promise.resolve(ok({ items: [], next_cursor: null })), list: () => Promise.resolve(ok({ items: [], next_cursor: null })) } as unknown as WorkpieceService;
    const heightfields = { load: () => Promise.resolve(fail({ code: 'unused', message: 'unused', is_retryable: false })), dispose: () => undefined };
    const resolution = new ResolutionService(api);
    return { services: { api, ws, workpieces, heightfields, resolution } as unknown as Services, handlers, topics, calls };
}

describe('session store', () => {
    beforeEach(() => setActivePinia(createPinia()));

    it('loads the explicit session when entering from a direct link', async () => {
        const replay = { ...SESSION, id: 'replay_mill', kind: 'replay' };
        const { services, topics } = fake_services([SESSION, replay]);
        const store = use_session_store();
        await store.start(services, { session_id: 'replay_mill' });
        expect(store.session?.id).toBe('replay_mill');
        expect(topics.map(topic => topic.kind)).toEqual(['warnings', 'machine_state']);
        expect(topics.every(topic => 'session_id' in topic && topic.session_id === 'replay_mill')).toBe(true);
        await store.load('missing');
        expect(store.session).toBeNull();
        expect(store.last_problem?.code).toBe('session_not_found');
        store.stop();
    });

    it('should load the first session, accept a missing first snapshot and subscribe to its machine state', async () => {
        const { services, handlers, topics } = fake_services([SESSION]);
        const store = use_session_store();
        await store.start(services);
        expect(store.phase).toBe('ready');
        expect(store.last_problem).toBeNull();
        expect(store.connection_state).toBe('connecting');
        expect(topics.map(topic => topic.kind)).toEqual(['warnings', 'machine_state']);
        handlers[1]!.on_snapshot!(make_snapshot({ snapshot_id: 2, is_paused: true }), 1);
        expect(use_machine_store().snapshot_id).toBe(2);
        expect(store.is_paused).toBe(true);
        expect(store.session_state_text).toBe('running');
        expect(store.warnings.map(w => w.code)).toEqual(['machine.unhomed_motion']);
    });

    it('uses the selected simulator definition and refreshes it when its loaded revision changes', async () => {
        const replay = { ...SESSION, id: 'replay_mill', kind: 'replay', machine_revision: 1 };
        const { services, handlers } = fake_services([replay]);
        const updated = { ...MILL_DEFINITION, name: 'Edited mill' };
        const fetch_definition = vi.spyOn(services.api, 'get_session_definition')
            .mockResolvedValueOnce(ok(MILL_DEFINITION)).mockResolvedValueOnce(ok(updated));
        const store = use_session_store();
        await store.start(services);
        const snapshot = make_snapshot({ snapshot_id: 2 });
        snapshot.session.machine_revision = 2;
        handlers[1]!.on_snapshot!(snapshot, 1);
        await Promise.resolve();
        expect(fetch_definition.mock.calls.map(([id]) => id)).toEqual(['replay_mill', 'replay_mill']);
        expect(use_machine_store().definition?.name).toBe('Edited mill');
        store.stop();
    });

    it('should report no_session when the bench runs no session', async () => {
        const { services, topics } = fake_services([]);
        const store = use_session_store();
        await store.start(services);
        expect(store.phase).toBe('no_session');
        expect(store.can_command).toBe(false);
        expect(topics).toHaveLength(0);
    });

    it('switches to the selected replay and runs one seek at a time with the latest target', async () => {
        const replay = { ...SESSION, id: 'replay_mill', kind: 'replay' } as const;
        const { services, handlers, topics } = fake_services([SESSION, replay]);
        const store = use_session_store();
        await store.start(services);
        await store.load(replay.id);
        expect(store.session?.id).toBe(replay.id);
        expect(topics.map(topic => 'session_id' in topic && topic.session_id)).toEqual([SESSION.id, SESSION.id, replay.id, replay.id]);
        const snapshot = make_snapshot({ snapshot_id: 1 });
        snapshot.session.can_seek = true;
        handlers[3]!.on_snapshot!(snapshot, 1);

        const response = ok({
            mode: 'replay', is_paused: true, speed: 1, speed_capped: false, sim_time_us: 0,
            max_sim_time_us: 5000, wall_to_sim_ratio: 0, can_step: true, can_seek: true,
        });
        let finish_first: () => void = () => { throw new Error('seek request did not start'); };
        const send = vi.spyOn(services.api, 'set_playback')
            .mockImplementationOnce(() => new Promise(resolve => { finish_first = () => resolve(response); }))
            .mockResolvedValue(response);
        const first = store.seek(1000);
        await store.seek(2000);
        await store.seek(3000);
        expect(send.mock.calls).toHaveLength(1);
        expect(store.seek_preview_us).toBe(3000);
        finish_first();
        await first;
        expect(send.mock.calls.map(([id, request]) => [id, request.seek_sim_time_us]))
            .toEqual([[replay.id, 1000], [replay.id, 3000]]);
        expect(store.seek_preview_us).toBeNull();
        expect(store.last_problem).toBeNull();
        store.stop();
    });

    it('should send pause and reset through the API and show a refused command', async () => {
        const { services, calls } = fake_services([SESSION]);
        const store = use_session_store();
        await store.start(services);
        await store.set_paused(true);
        expect(store.last_problem).toBeNull();
        await store.reset();
        expect(calls).toEqual(['playback live_mill_3axis_300 true', 'reset live_mill_3axis_300']);
        expect(store.last_problem).toEqual({ code: 'session_state_conflict', message: 'busy' });
        expect(store.can_command).toBe(true);
        store.stop();
        expect(store.phase).toBe('idle');
        expect(store.connection_state).toBe('closed');
    });
});
