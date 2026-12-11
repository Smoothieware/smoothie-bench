// External
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import type { Topic, WorkpieceChangeEntry } from '@shared-types/generated';
import type { Services } from '../services';
import type { LoadedBatch, LoadedTile } from '../services/heightfield_protocol';
import { is_snapshot, is_server_message, is_tile_list, is_workpiece_journal, is_workpiece_summary } from '../services/guards';
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';
import type { ConnectionState, TopicHandlers, WorkpieceChanges } from '../services/WebSocketService';
import { FETCH_INTERVAL_MS, MAX_IN_FLIGHT, MAX_TILE_RETRIES, POLL_INTERVAL_MS, SNAPSHOT_GRACE_MS, use_workpiece_store } from '../stores/workpiece';
import { BATCH_MAX_TILES, BATCH_THRESHOLD, TILE_FETCH_MIN_INTERVAL_MS } from '../stores/tile_request_queue';
import { make_snapshot, make_summary } from './fixtures';

/** SYNTHETIC 2 x 1 tile whose samples all equal `height`. */
function tile(height: number, epoch = 1): LoadedTile {
    return {
        width: 2, height: 1, level: 0, epoch, version: 1, pitch_mm: 0.1, origin_x_mm: 0, origin_y_mm: 0,
        top: Float32Array.from([height, height]), bottom: Float32Array.from([0, 0]), etag: null,
    };
}

/** A load waiting for the test to answer it. */
interface HeldLoad {
    path: string;
    answer: (result: ServiceResult<LoadedTile>) => void;
}

/** Scriptable fake services; every call is recorded. */
function fake_services(options: {
    tiles?: string[]; is_held?: boolean; ws_state?: ConnectionState;
    batch_answer?: (tiles: string[]) => ServiceResult<LoadedBatch>;
} = {}) {
    const script = {
        tiles: options.tiles ?? ['z/0/0/0/0', 'z/0/1/0/0'],
        epoch: 1,
        version: 10,
        list_calls: 0,
        material_calls: 0,
        loads: [] as string[],
        batches: [] as string[][],
        held: [] as HeldLoad[],
        journal_calls: [] as number[],
        journal: { is_complete: true, epoch: 1, changes: [] as WorkpieceChangeEntry[] },
        topics: [] as Topic[],
        handlers: [] as TopicHandlers[],
        ws_state: options.ws_state ?? 'open',
        state_listeners: new Set<(state: ConnectionState) => void>(),
        height: 5,
        created: [] as unknown[],
        active: 0,
        max_active: 0,
    };
    const workpieces = {
        materials: () => {
            script.material_calls += 1;
            return Promise.resolve(ok({ items: [{ material_index: 1, color_srgb: [script.material_calls, 0, 0] }], next_cursor: null }));
        },
        list: () => Promise.resolve(ok({ items: [], next_cursor: null })),
        list_tiles: () => {
            script.list_calls += 1;
            return Promise.resolve(ok({
                epoch: script.epoch, version: script.version,
                items: script.tiles.map(name => ({ tile: name, version: 1, bytes: 0 })),
            }));
        },
        heightfield_path: (_s: string, _w: string, name: string) => `/tiles/${name}`,
        heightfield_batch_path: () => '/tiles:batch',
        heightfield_batch_body: (tiles: string[], etags: Record<string, string>) => ({ tiles, if_none_match: etags, representation: 'heightfield' }),
        get_journal: (_s: string, _w: string, since: number) => {
            script.journal_calls.push(since);
            return Promise.resolve(ok({ workpiece_id: 'wp_main', since, version: script.version, reason: null, ...script.journal }));
        },
        create: (_s: string, body: unknown) => {
            script.created.push(body);
            // The server echoes the stock origin in the summary.
            const origin = (body as { origin_in_machine_mm: [number, number, number] }).origin_in_machine_mm;
            return Promise.resolve(ok(make_summary({ epoch: 1, origin_in_machine_mm: origin })));
        },
        reset: () => Promise.resolve(ok(make_summary({ epoch: 2 }))),
        remove: () => Promise.resolve(ok(undefined)),
        estimate: () => Promise.resolve(fail({ code: 'x', message: 'x', is_retryable: false })),
        export_url: (_s: string, _w: string, format: string) => `/export?format=${format}`,
    };
    const heightfields = {
        load: (path: string): Promise<ServiceResult<LoadedTile>> => {
            script.loads.push(path);
            script.active += 1;
            script.max_active = Math.max(script.max_active, script.active);
            if (options.is_held === true) {
                return new Promise(resolve => script.held.push({
                    path, answer: result => { script.active -= 1; resolve(result); },
                }));
            }
            script.active -= 1;
            return Promise.resolve(ok(tile(script.height, script.epoch)));
        },
        load_batch: (_path: string, body: { tiles: string[] }): Promise<ServiceResult<LoadedBatch>> => {
            script.batches.push(body.tiles);
            return Promise.resolve(options.batch_answer?.(body.tiles) ?? ok({
                tiles: body.tiles.map((name): [string, LoadedTile] => [name, tile(script.height, script.epoch)]),
                unchanged: [], missing: [], busy: [], failed: [],
            }));
        },
        dispose: () => undefined,
    };
    const ws = {
        get connection_state() { return script.ws_state; },
        on_state: (callback: (state: ConnectionState) => void) => { script.state_listeners.add(callback); return () => script.state_listeners.delete(callback); },
        subscribe: (topic: Topic, handlers: TopicHandlers) => { script.topics.push(topic); script.handlers.push(handlers); return () => undefined; },
    };
    return { services: { workpieces, heightfields, ws } as unknown as Services, script };
}

/** Lets timers and promises run for `ms` milliseconds. */
async function settle(ms = FETCH_INTERVAL_MS + 1): Promise<void> {
    await vi.advanceTimersByTimeAsync(ms);
}

/** A journal entry. */
function entry(version: number, kind: string, tiles: string[]): WorkpieceChangeEntry {
    return { version, kind, tiles, source: 'milling', sim_time_us: 0 };
}

describe('workpiece store', () => {
    beforeEach(() => {
        setActivePinia(createPinia());
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date', 'performance'] });
    });
    afterEach(() => vi.useRealTimers());

    it('should subscribe to the changes, list the tiles and fetch each once the throttle interval passed', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        expect(script.topics).toEqual([{ kind: 'workpiece_changes', session_id: 'live', workpiece_id: 'wp_main', since: null }]);
        await settle(1);
        expect(script.loads).toEqual([]);
        await settle();
        expect(script.loads).toEqual(['/tiles/z/0/0/0/0', '/tiles/z/0/1/0/0']);
        expect(store.column_count).toBe(2);
        const updates = store.take_updates();
        expect(updates.is_cleared).toBe(true);
        expect([...updates.columns.keys()].sort()).toEqual(['0/0', '1/0']);
        expect(store.take_updates().columns.size).toBe(0);
    });

    it('should refetch only the listed Z tiles of an edit, coalescing duplicates and ignoring other axes', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        script.loads.length = 0;
        script.handlers[0]!.on_workpiece_changes!({
            type: 'workpiece_changes', subscription_id: 's1', seq: 1, session_id: 'live', workpiece_id: 'wp_main', epoch: 1,
            changes: [entry(11, 'edit', ['z/0/1/0/0', 'x/0/0/0/0']), entry(12, 'edit', ['z/0/1/0/0'])],
        } satisfies WorkpieceChanges);
        await settle();
        expect(script.loads).toEqual([]);
        await settle(TILE_FETCH_MIN_INTERVAL_MS - FETCH_INTERVAL_MS);
        expect(script.loads).toEqual(['/tiles/z/0/1/0/0']);
        // an entry at or below the cursor (a replay after reconnect) changes nothing
        store.handle_changes(1, [entry(12, 'edit', ['z/0/0/0/0'])]);
        await settle();
        expect(script.loads).toHaveLength(1);
    });

    it('retries a busy heightfield while keeping the cached tile, and removes it on a genuine 404', async () => {
        const name = 'z/0/0/0/0';
        const { services, script } = fake_services({ tiles: [name], is_held: true });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        script.held.shift()!.answer(ok(tile(5)));
        await settle();
        expect(store.column_count).toBe(1);
        store.take_updates();

        store.handle_changes(1, [entry(11, 'edit', [name])]);
        await settle(TILE_FETCH_MIN_INTERVAL_MS);
        for (let attempt = 0; attempt <= MAX_TILE_RETRIES; attempt += 1) {
            script.held.shift()!.answer(fail({ code: 'tile_busy', message: 'The tile is being published', is_retryable: true, http_status: 503 }));
            await settle(TILE_FETCH_MIN_INTERVAL_MS);
        }
        expect(store.column_count).toBe(1);
        expect(store.last_problem).toBeNull();
        expect(store.take_updates().columns.size).toBe(0);
        expect(script.held).toHaveLength(1);
        script.held.shift()!.answer(ok(tile(4)));
        await settle();
        expect(store.take_updates().columns.size).toBe(1);
        expect(store.last_problem).toBeNull();

        store.handle_changes(1, [entry(12, 'edit', [name])]);
        await settle(TILE_FETCH_MIN_INTERVAL_MS);
        script.held.shift()!.answer(fail({ code: 'http_404', message: 'HTTP 404', is_retryable: false, http_status: 404 }));
        await settle();
        expect(store.column_count).toBe(0);
        expect(script.held).toHaveLength(0);
    });

    it('reports the server tile error when all retries fail', async () => {
        const { services, script } = fake_services({ tiles: ['z/0/0/0/0'], is_held: true });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        const unavailable = fail({ code: 'unavailable', message: 'Tile service unavailable', is_retryable: true, http_status: 503 });

        for (let attempt = 0; attempt < MAX_TILE_RETRIES; attempt += 1) {
            script.held.shift()!.answer(unavailable);
            await settle(TILE_FETCH_MIN_INTERVAL_MS);
            expect(store.last_problem).toBeNull();
        }
        script.held.shift()!.answer(unavailable);
        await settle();

        expect(script.held).toHaveLength(0);
        expect(store.last_problem).toMatchObject({ code: 'unavailable', message: 'Tile service unavailable' });
    });

    it('should refetch the tiles of a level change without a resync, so the view can geomorph (plan 12 AR-22)', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        store.take_updates();
        script.loads.length = 0;
        store.handle_changes(1, [entry(11, 'level_change', ['z/0/0/0/0', 'z/1/0/0/0'])]);
        await settle(TILE_FETCH_MIN_INTERVAL_MS);
        expect(script.list_calls).toBe(1);
        expect(script.loads.sort()).toEqual(['/tiles/z/0/0/0/0', '/tiles/z/1/0/0/0']);
        expect(store.take_updates().is_cleared).toBe(false);
    });

    it('should install a signed tile from the precision-window journal without reloading the tile list', async () => {
        const { services, script } = fake_services({ tiles: [] });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        store.take_updates();
        store.handle_changes(1, [entry(11, 'precision_window_change', ['z/-4/0/0/0', 'x/-4/0/0/0'])]);
        await settle();
        expect(script.list_calls).toBe(1);
        expect(script.loads).toEqual(['/tiles/z/-4/0/0/0']);
        expect(store.take_updates().columns.get('0/0@-4')).toBeDefined();
    });

    it('should drop every tile on a reset entry and load the tile list again', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        store.take_updates();
        script.tiles = ['z/0/0/0/0'];
        script.version = 20;
        store.handle_changes(1, [entry(20, 'reset', [])]);
        expect(store.column_count).toBe(0);
        await settle();
        expect(script.list_calls).toBe(2);
        expect(store.column_count).toBe(1);
        expect(store.get_column('1/0')).toBeUndefined();
    });

    it('should resync when the epoch of a snapshot summary changes', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary({ epoch: 1 }), 'snapshot');
        await settle();
        script.epoch = 2;
        store.apply_summary(make_summary({ epoch: 2 }), 'snapshot');
        await settle();
        expect(script.list_calls).toBe(2);
        expect(store.column_count).toBe(2);
    });

    it('should preserve the new epoch tile request when an older read for the same key finishes', async () => {
        const { services, script } = fake_services({ tiles: ['z/0/0/0/0'], is_held: true });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary({ epoch: 1 }), 'snapshot');
        await settle();
        expect(script.held).toHaveLength(1);

        script.epoch = 2;
        store.apply_summary(make_summary({ epoch: 2 }), 'snapshot');
        await settle();
        expect(script.list_calls).toBe(2);
        expect(script.held).toHaveLength(1);
        script.held.shift()!.answer(ok(tile(5, 1)));
        await settle();
        expect(store.column_count).toBe(0);
        expect(script.held).toHaveLength(1);
        script.held.shift()!.answer(ok(tile(4, 2)));
        await settle();
        expect(store.get_column('0/0')?.top[0]).toBe(4);
        expect(store.queued_count()).toBe(0);
    });

    it('does not rebuild a column for a matching entity tag or an already absent tile', async () => {
        const name = 'z/0/0/0/0';
        const missing = 'z/0/1/0/0';
        const { services, script } = fake_services({ tiles: [name], is_held: true });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        const result = ok({ ...tile(5), etag: '"e1-v1-l0-hf"' });
        script.held.shift()!.answer(result);
        await settle();
        expect(store.take_updates().columns.size).toBe(1);
        const revision = store.revision;

        store.handle_changes(1, [entry(11, 'level_change', [name, missing])]);
        await settle(TILE_FETCH_MIN_INTERVAL_MS);
        for (const request of script.held.splice(0)) {
            request.answer(request.path.endsWith(name) ? result : fail({
                code: 'tile_not_found', message: 'Tile withdrawn', is_retryable: false, http_status: 404,
            }));
        }
        await settle();
        expect(store.revision).toBe(revision);
        expect(store.take_updates().columns.size).toBe(0);
    });

    it('should never have more than the in-flight cap of tile requests and coalesce a tile changed while loading', async () => {
        // Fewer waiting tiles than BATCH_THRESHOLD: they go as single reads, so the cap on requests is visible.
        const tiles = Array.from({ length: BATCH_THRESHOLD - 1 }, (_, i) => `z/0/${i}/0/0`);
        const { services, script } = fake_services({ tiles, is_held: true });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        expect(script.loads).toHaveLength(MAX_IN_FLIGHT);
        expect(store.in_flight_count).toBe(MAX_IN_FLIGHT);
        await settle(500);
        expect(script.loads).toHaveLength(MAX_IN_FLIGHT);
        // tile 0 changes while its request is in flight: it is requested once more after its answer, not twice
        store.handle_changes(1, [entry(11, 'edit', ['z/0/0/0/0', 'z/0/0/0/0'])]);
        for (let round = 0; round < 12; round += 1) {
            for (const held of script.held.splice(0)) {
                held.answer(ok(tile(1)));
            }
            await settle();
        }
        expect(script.loads.filter(path => path === '/tiles/z/0/0/0/0')).toHaveLength(2);
        expect(script.loads).toHaveLength(tiles.length + 1);
        expect(script.max_active).toBeLessThanOrEqual(MAX_IN_FLIGHT);
        expect(store.queued_count()).toBe(0);
        expect(store.column_count).toBe(tiles.length);
    });

    it('should read a backlog of tiles with batched requests and fall back to single reads for a few', async () => {
        const tiles = Array.from({ length: 150 }, (_, i) => `z/0/${i}/0/0`);
        const { services, script } = fake_services({ tiles });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle(500);
        expect(script.loads).toEqual([]);
        expect(script.batches.map(batch => batch.length)).toEqual([BATCH_MAX_TILES, BATCH_MAX_TILES, 150 - 2 * BATCH_MAX_TILES]);
        expect(script.batches.flat().sort()).toEqual([...tiles].sort());
        expect(store.column_count).toBe(150);
        expect(store.queued_count()).toBe(0);
        expect(store.in_flight_count).toBe(0);
    });

    it('should give each batched tile the outcome a single read would: missing drops it, busy and failed retry, unchanged keeps it', async () => {
        const tiles = Array.from({ length: BATCH_THRESHOLD + 2 }, (_, i) => `z/0/${i}/0/0`);
        let calls = 0;
        const { services, script } = fake_services({
            tiles,
            batch_answer: names => {
                calls += 1;
                if (calls > 1) return ok({ tiles: names.map((name): [string, LoadedTile] => [name, tile(5)]), unchanged: [], missing: [], busy: [], failed: [] });
                return ok({
                    tiles: names.slice(3).map((name): [string, LoadedTile] => [name, tile(5)]),
                    unchanged: [], missing: [names[0] ?? ''], busy: [names[1] ?? ''], failed: [names[2] ?? ''],
                });
            },
        });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle(2000);
        // The missing tile is not asked again; the busy and the failed one are (as singles, only two were left).
        const first = tiles[0] ?? '';
        expect(script.batches.flat().filter(name => name === first)).toHaveLength(1);
        expect(script.loads).toEqual([`/tiles/${tiles[1]}`, `/tiles/${tiles[2]}`]);
        expect(store.column_count).toBe(tiles.length - 1);
    });

    it('should show a whole batch failing as the tile error and retry its tiles', async () => {
        const tiles = Array.from({ length: BATCH_THRESHOLD }, (_, i) => `z/0/${i}/0/0`);
        let calls = 0;
        const { services, script } = fake_services({
            tiles,
            batch_answer: names => {
                calls += 1;
                return calls === 1 ? fail({ code: 'network_unreachable', message: 'down', is_retryable: true })
                    : ok({ tiles: names.map((name): [string, LoadedTile] => [name, tile(5)]), unchanged: [], missing: [], busy: [], failed: [] });
            },
        });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle(2000);
        expect(script.batches).toHaveLength(2);
        expect(store.column_count).toBe(BATCH_THRESHOLD);
        expect(store.last_problem).toBeNull();
    });

    it('should poll the journal at most five times a second while the socket is down, and not while it is open', async () => {
        const down = fake_services({ ws_state: 'closed' });
        const store = use_workpiece_store();
        store.start(down.services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        down.script.journal_calls.length = 0;
        down.script.journal.changes = [entry(11, 'edit', ['z/0/0/0/0'])];
        await settle(1000);
        expect(down.script.journal_calls.length).toBeGreaterThan(0);
        expect(down.script.journal_calls.length).toBeLessThanOrEqual(1000 / POLL_INTERVAL_MS);
        expect(down.script.journal_calls[0]).toBe(10);
        expect(down.script.journal_calls.at(-1)).toBe(11);
        store.stop();

        setActivePinia(createPinia());
        const up = fake_services({ ws_state: 'open' });
        const other = use_workpiece_store();
        other.start(up.services, 'live');
        other.apply_summary(make_summary(), 'snapshot');
        await settle(1000);
        expect(up.script.journal_calls).toEqual([]);
    });

    it('should resync from a truncated journal poll', async () => {
        const { services, script } = fake_services({ ws_state: 'closed' });
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        script.journal.is_complete = false;
        await settle(POLL_INTERVAL_MS + 1);
        expect(script.list_calls).toBeGreaterThanOrEqual(2);
    });

    it('recovers a socket gap from the journal before advancing to a newer notification', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'snapshot');
        await settle();
        script.loads.length = 0;
        const missing = entry(11, 'edit', ['z/0/0/0/0']);
        const newest = entry(12, 'edit', ['z/0/1/0/0']);
        script.version = 11;
        script.journal.changes = [missing];
        script.handlers[0]?.on_gap?.({ reason: 'sequence', missed: 1 });
        script.handlers[0]?.on_workpiece_changes?.({
            type: 'workpiece_changes', subscription_id: 's1', seq: 3, session_id: 'live',
            workpiece_id: 'wp_main', epoch: 1, changes: [newest],
        });
        script.version = 12;
        script.journal.changes = [missing, newest];
        await settle(POLL_INTERVAL_MS + FETCH_INTERVAL_MS + 1);
        expect(script.journal_calls).toEqual([10, 11]);
        expect(script.list_calls).toBe(1);
        expect(script.loads).toEqual(['/tiles/z/0/0/0/0', '/tiles/z/0/1/0/0']);
        store.stop();
    });

    it('should read the material table again at each start, so edited colours show', async () => {
        const { services } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        await settle();
        store.start(services, 'live');
        await settle();
        expect(store.materials[0]?.color_srgb).toEqual([2, 0, 0]);
    });

    it('should create, reset and delete through the service and take the stock origin from the summary', async () => {
        const { services, script } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        expect(store.origin_mm).toEqual([0, 0, 0]);
        const body = {
            id: 'wp_main', name: 'Stock', shape: { kind: 'box' as const, size_mm: [10, 10, 5] as [number, number, number] },
            origin_in_machine_mm: [100, 50, -20] as [number, number, number], material: 'aluminium_6061', pitch_mm: 0.1,
            resolution_mode: 'inherit', rotation_deg: [0, 0, 0] as [number, number, number],
        };
        expect(await store.create(body)).toBe(true);
        expect(script.created).toEqual([body]);
        expect(store.summary?.id).toBe('wp_main');
        expect(store.origin_mm).toEqual([100, 50, -20]);
        await settle();
        expect(await store.reset()).toBe(true);
        expect(store.summary?.epoch).toBe(2);
        expect(store.export_url('stl')).toBe('/export?format=stl');
        expect(await store.remove()).toBe(true);
        expect(store.summary).toBeNull();
        expect(store.column_count).toBe(0);
        expect(store.take_updates().is_cleared).toBe(true);
    });

    it('should keep the summary when a snapshot without workpiece arrives right after an HTTP create, then clear it', async () => {
        const { services } = fake_services();
        const store = use_workpiece_store();
        store.start(services, 'live');
        store.apply_summary(make_summary(), 'http');
        store.apply_summary(null, 'snapshot');
        expect(store.summary).not.toBeNull();
        await settle(SNAPSHOT_GRACE_MS + 10);
        store.apply_summary(null, 'snapshot');
        expect(store.summary).toBeNull();
    });
});

describe('workpiece guards', () => {
    it('should accept summaries, tile lists, journals and snapshots that carry a workpiece', () => {
        expect(is_workpiece_summary(make_summary())).toBe(true);
        expect(is_workpiece_summary({ ...make_summary(), bounds_min_mm: [0, 0] })).toBe(false);
        expect(is_tile_list({ epoch: 1, version: 2, items: [{ tile: 'z/0/0/0/0', version: 1, bytes: 10 }] })).toBe(true);
        expect(is_tile_list({ epoch: 1, version: 2, items: [{ version: 1 }] })).toBe(false);
        expect(is_workpiece_journal({ workpiece_id: 'a', epoch: 1, since: 0, version: 1, is_complete: true, reason: null, changes: [entry(1, 'edit', ['z/0/0/0/0'])] })).toBe(true);
        expect(is_workpiece_journal({ epoch: 1, version: 1, is_complete: 'yes', changes: [] })).toBe(false);
        expect(is_snapshot(make_snapshot({ workpiece: make_summary() }))).toBe(true);
        expect(is_snapshot({ ...make_snapshot(), workpiece: { id: 3 } })).toBe(false);
    });

    it('should validate the workpiece_changes WebSocket message', () => {
        const message = { type: 'workpiece_changes', subscription_id: 's1', seq: 1, session_id: 's', workpiece_id: 'w', epoch: 1, changes: [entry(1, 'edit', [])] };
        expect(is_server_message(message)).toBe(true);
        expect(is_server_message({ ...message, changes: [{ kind: 'edit' }] })).toBe(false);
    });
});
