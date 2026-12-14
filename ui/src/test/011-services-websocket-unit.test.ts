// External
import { describe, expect, it, vi } from 'vitest';

// Ours
import type { ClientMessage, Snapshot, Topic } from '@shared-types/generated';
import {
    PING_INTERVAL_MS,
    PONG_TIMEOUT_MS,
    RECONNECT_CAP_MS,
    WebSocketService,
    reconnect_base_delay,
} from '../services/WebSocketService';
import type { ConnectionState, SocketLike, TimerApi } from '../services/WebSocketService';
import { is_server_message } from '../services/guards';
import { make_snapshot } from './fixtures';

/** A scripted socket: records sent frames; the test drives open, message and close. */
class FakeSocket implements SocketLike {
    public readyState = 0;
    public onopen: ((event: Event) => void) | null = null;
    public onmessage: ((event: MessageEvent) => void) | null = null;
    public onclose: ((event: CloseEvent) => void) | null = null;
    public onerror: ((event: Event) => void) | null = null;
    public readonly sent: ClientMessage[] = [];
    public close_code: number | null = null;

    /** Records one frame. */
    public send(data: string): void {
        this.sent.push(JSON.parse(data) as ClientMessage);
    }

    /** Records the close request (the test fires `onclose` itself). */
    public close(code?: number): void {
        this.close_code = code ?? 1000;
    }

    /** Simulates the open event. */
    public open(): void {
        this.readyState = 1;
        this.onopen?.(new Event('open'));
    }

    /** Simulates a server frame. */
    public receive(message: unknown): void {
        this.onmessage?.({ data: JSON.stringify(message) } as MessageEvent);
    }

    /** Simulates the close event. */
    public closed(code: number): void {
        this.readyState = 3;
        this.onclose?.({ code } as CloseEvent);
    }
}

/** Manual timers: `run_next` fires the earliest pending callback. */
class FakeTimers implements TimerApi {
    public readonly pending: { id: number; ms: number; callback: () => void }[] = [];
    private next = 0;

    public set_timeout(callback: () => void, ms: number): unknown {
        this.next += 1;
        this.pending.push({ id: this.next, ms, callback });
        return this.next;
    }

    public clear_timeout(handle: unknown): void {
        const index = this.pending.findIndex(item => item.id === handle);
        if (index >= 0) {
            this.pending.splice(index, 1);
        }
    }

    public now(): number {
        return 1234;
    }

    public random(): number {
        return 0.5;
    }

    /** Fires the earliest timer and returns its delay. */
    public run_next(): number {
        const item = this.pending.shift();
        if (item === undefined) {
            throw new Error('no pending timer');
        }
        item.callback();
        return item.ms;
    }

    /** Fires the UI's list-delivery timer without advancing the heartbeat. */
    public flush_list(): void {
        const index = this.pending.findIndex(item => item.ms === 100);
        const item = index === -1 ? undefined : this.pending.splice(index, 1)[0];
        if (item === undefined) throw new Error('no pending list timer');
        item.callback();
    }
}

const WELCOME = { type: 'welcome', connection_id: 'c1', api_version: 1, server_time: '2026-11-23T10:00:00Z' };
const TOPIC: Topic = { kind: 'machine_state', session_id: 'live_mill', hz: null };

/** A service plus its sockets and timers. */
function setup(): { service: WebSocketService; sockets: FakeSocket[]; timers: FakeTimers; states: ConnectionState[] } {
    const sockets: FakeSocket[] = [];
    const timers = new FakeTimers();
    const service = new WebSocketService({
        url: 'ws://bench/api/v1/ws',
        socket_factory: () => { const socket = new FakeSocket(); sockets.push(socket); return socket; },
        request_frame: queueMicrotask,
        timers,
    });
    const states: ConnectionState[] = [];
    service.on_state(state => states.push(state));
    return { service, sockets, timers, states };
}

describe('WebSocketService', () => {
    it('validates generated process pushes and rejects unsafe sequences and unknown tags', () => {
        const message = {
            type: 'process_status', subscription_id: 'processes', seq: 1,
            process: {
                process_id: 'firmware:board0', kind: 'firmware', state: 'running', subject: 'board0',
                pid: 123, started_at: null, last_exit: null, restarts: 0, rss_bytes: 4096, cpu_percent: 8,
            },
        };
        expect(is_server_message(message)).toBe(true);
        expect(is_server_message({ ...message, seq: Number.MAX_SAFE_INTEGER + 1 })).toBe(false);
        expect(is_server_message({ ...message, seq: 0 })).toBe(false);
        expect(is_server_message({ ...message, process: { ...message.process, state: 'invented' } })).toBe(false);
        expect(is_server_message({ ...message, type: 'constructor' })).toBe(false);
    });

    it('discards pending and incoming data from the old socket after a close', async () => {
        const { service, sockets, timers } = setup();
        const on_snapshot = vi.fn();
        service.subscribe(TOPIC, { on_snapshot });
        service.connect();
        const old_socket = sockets[0]!;
        old_socket.open();
        old_socket.receive(WELCOME);
        old_socket.receive({ type: 'subscribed', id: 'c1', subscription_id: 'old' });
        old_socket.receive({ type: 'machine_state', subscription_id: 'old', seq: 1, snapshot: make_snapshot({ snapshot_id: 1 }) });
        old_socket.closed(1006);
        old_socket.receive(WELCOME);
        expect(service.connection_state).toBe('reconnecting');
        await Promise.resolve();
        expect(on_snapshot).not.toHaveBeenCalled();

        timers.run_next();
        const socket = sockets[1]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: 'new' });
        socket.receive({ type: 'machine_state', subscription_id: 'new', seq: 1, snapshot: make_snapshot({ snapshot_id: 2 }) });
        await Promise.resolve();
        expect(on_snapshot).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ snapshot_id: 2 }), 1);
    });

    it('should send hello on open and subscribe registered topics after welcome', () => {
        const { service, sockets, states } = setup();
        service.subscribe(TOPIC, {});
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        expect(socket.sent[0]).toEqual({ type: 'hello', client: 'smoothie-bench-ui', api_version: 1 });
        socket.receive(WELCOME);
        expect(socket.sent[1]).toEqual({ type: 'subscribe', id: 'c1', topics: [TOPIC] });
        expect(states).toEqual(['connecting', 'open']);
    });

    it('should deliver only the latest of several snapshots received in one task', async () => {
        const { service, sockets } = setup();
        const delivered: number[] = [];
        service.subscribe(TOPIC, { on_snapshot: (snapshot: Snapshot) => delivered.push(snapshot.snapshot_id) });
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: '1s1' });
        for (const id of [1, 2, 3]) {
            socket.receive({ type: 'machine_state', subscription_id: '1s1', seq: id, snapshot: make_snapshot({ snapshot_id: id }) });
        }
        await Promise.resolve();
        expect(delivered).toEqual([3]);
    });

    it('should deliver ordered input edges and explicit history gaps', () => {
        const { service, sockets, timers } = setup();
        const delivered: Array<number | null | string> = [];
        service.subscribe({ kind: 'inputs', session_id: 'mill' }, {
            on_inputs: rows => delivered.push(rows[0]?.level ?? null),
            on_input_gap: dropped => delivered.push(dropped === null ? 'reset' : `gap:${dropped}`),
        });
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: '1s1' });
        const input = (seq: number, level: number) => ({
            type: 'input_state', subscription_id: '1s1', seq,
            inputs: [{ board_id: 'board0', pin: 'PA0', role: 'probe', level, source: 'model', since_sim_time_us: 95 }],
        });
        socket.receive(input(1, 0));
        socket.receive(input(2, 1));
        socket.receive(input(3, 0));
        socket.receive({ type: 'input_gap', subscription_id: '1s1', seq: 4, dropped: 7 });
        socket.receive(input(5, 1));
        socket.receive({ type: 'input_gap', subscription_id: '1s1', seq: 6, dropped: null });
        socket.receive(input(7, 0));
        expect(delivered).toEqual([]);
        timers.flush_list();
        expect(delivered).toEqual([0, 1, 0, 'gap:7', 1, 'reset', 0]);
    });

    it('bounds a burst of input updates and reports omitted transitions before delivering the remaining edges', () => {
        const { service, sockets, timers } = setup();
        const on_inputs = vi.fn();
        const on_input_gap = vi.fn();
        service.subscribe({ kind: 'inputs', session_id: 'mill' }, { on_inputs, on_input_gap });
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: 'inputs' });
        for (let seq = 1; seq <= 70; seq += 1) {
            socket.receive({ type: 'input_state', subscription_id: 'inputs', seq, inputs: [
                { board_id: 'board0', pin: 'PA0', role: 'probe', level: seq % 2, source: 'model', since_sim_time_us: seq },
            ] });
        }
        timers.flush_list();
        expect(on_input_gap).toHaveBeenCalledExactlyOnceWith(6);
        expect(on_inputs).toHaveBeenCalledTimes(64);
        expect(on_inputs).toHaveBeenNthCalledWith(1, [expect.objectContaining({ since_sim_time_us: 7 })]);
        expect(on_inputs).toHaveBeenLastCalledWith([expect.objectContaining({ since_sim_time_us: 70 })]);
    });

    it('coalesces repeated tile edits and reports a sequence gap instead of advancing the journal cursor', async () => {
        const { service, sockets } = setup();
        const on_workpiece_changes = vi.fn();
        const on_gap = vi.fn();
        service.subscribe({ kind: 'workpiece_changes', session_id: 'mill', workpiece_id: 'stock', since: null }, { on_workpiece_changes, on_gap });
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: 'workpiece' });
        const change = (seq: number, version: number, tiles: string[]) => ({
            type: 'workpiece_changes', subscription_id: 'workpiece', seq, session_id: 'mill', workpiece_id: 'stock', epoch: 1,
            changes: [{ version, kind: 'level_change', tiles, source: 'model', sim_time_us: 1 }],
        });
        socket.receive(change(1, 7, ['z/0/0/0/0', 'z/1/0/0/0']));
        socket.receive(change(2, 8, ['z/0/0/0/0', 'z/2/0/0/0']));
        await Promise.resolve();
        expect(on_workpiece_changes).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
            changes: [
                expect.objectContaining({ version: 7, tiles: ['z/1/0/0/0'] }),
                expect.objectContaining({ version: 8, tiles: ['z/0/0/0/0', 'z/2/0/0/0'] }),
            ],
        }));
        socket.receive(change(4, 10, ['z/3/0/0/0']));
        await Promise.resolve();
        expect(on_gap).toHaveBeenCalledExactlyOnceWith({ reason: 'sequence', missed: 1 });
        expect(on_workpiece_changes).toHaveBeenCalledTimes(1);
    });

    it('should drop frames that do not match the contract', async () => {
        const { service, sockets } = setup();
        const on_snapshot = vi.fn();
        const spy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        service.subscribe(TOPIC, { on_snapshot });
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        socket.receive({ type: 'subscribed', id: 'c1', subscription_id: '1s1' });
        socket.receive({ type: 'machine_state', subscription_id: '1s1', seq: 1, snapshot: { snapshot_id: 'bad' } });
        socket.onmessage?.({ data: 'not json' } as MessageEvent);
        await Promise.resolve();
        spy.mockRestore();
        expect(on_snapshot).not.toHaveBeenCalled();
    });

    it('should log a late simulator answer as a warning and any other unclaimed server error as an error', () => {
        const { service, sockets } = setup();
        const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        const frame = (code: string) => ({ type: 'error', id: null, error: { code, message: 'x', details: null, request_id: 'c9', docs: '/d' } });
        socket.receive(frame('simulator_stalled'));
        expect(warn).toHaveBeenCalledTimes(1);
        expect(error).not.toHaveBeenCalled();
        socket.receive(frame('internal'));
        expect(error).toHaveBeenCalledTimes(1);
        error.mockRestore();
        warn.mockRestore();
    });

    it('should reconnect with backoff and re-subscribe after an unexpected close', () => {
        const { service, sockets, timers, states } = setup();
        service.subscribe(TOPIC, {});
        service.connect();
        sockets[0]!.open();
        sockets[0]!.receive(WELCOME);
        timers.pending.length = 0;
        sockets[0]!.closed(1006);
        expect(states.at(-1)).toBe('reconnecting');
        expect(timers.run_next()).toBe(reconnect_base_delay(0));
        const second = sockets[1]!;
        second.open();
        second.receive(WELCOME);
        expect(second.sent.map(message => message.type)).toEqual(['hello', 'subscribe']);
        expect(states.at(-1)).toBe('open');
    });

    it('should cap the reconnect delay and not reconnect after a fatal close code', () => {
        expect(reconnect_base_delay(0)).toBe(250);
        expect(reconnect_base_delay(4)).toBe(4000);
        expect(reconnect_base_delay(9)).toBe(RECONNECT_CAP_MS);
        const { service, sockets, timers, states } = setup();
        service.connect();
        sockets[0]!.open();
        sockets[0]!.closed(4002);
        expect(states.at(-1)).toBe('closed');
        expect(timers.pending).toHaveLength(0);
    });

    it('should ping after the interval and close with 4000 when no pong arrives', () => {
        const { service, sockets, timers } = setup();
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        expect(timers.run_next()).toBe(PING_INTERVAL_MS);
        expect(socket.sent.at(-1)).toEqual({ type: 'ping', t: 1234 });
        expect(timers.run_next()).toBe(PONG_TIMEOUT_MS);
        expect(socket.close_code).toBe(4000);
    });

    it('should send unsubscribe and stop reconnecting on disconnect', () => {
        const { service, sockets, timers } = setup();
        const unsubscribe = service.subscribe(TOPIC, {});
        service.connect();
        const socket = sockets[0]!;
        socket.open();
        socket.receive(WELCOME);
        unsubscribe();
        expect(socket.sent.at(-1)).toEqual({ type: 'unsubscribe', id: 'c1' });
        expect(service.subscription_count).toBe(0);
        service.disconnect();
        expect(socket.close_code).toBe(1000);
        expect(timers.pending).toHaveLength(0);
        expect(service.connection_state).toBe('closed');
    });
});
