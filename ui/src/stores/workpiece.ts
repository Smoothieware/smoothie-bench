// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { MaterialView, WorkpieceChangeEntry, WorkpieceCreate, WorkpieceSummary } from '@shared-types/generated';
import { column_key, type TileColumn, combine_layers, parse_column_key, parse_tile_id } from '../format/tile_columns';
import type { Services } from '../services';
import type { LoadedBatch, LoadedTile } from '../services/heightfield_protocol';
import type { ServiceError, ServiceResult } from '../services/result';
import type { ExportFormat, WorkpieceEstimate } from '../services/WorkpieceService';

import { held_etags, tile_outcomes } from './tile_batch_outcome';
import { TileRequestQueue } from './tile_request_queue';
export { BATCH_MAX_TILES, BATCH_THRESHOLD, FETCH_INTERVAL_MS, MAX_IN_FLIGHT, TILE_FETCH_MIN_INTERVAL_MS } from './tile_request_queue';

/** Journal polling interval while the WebSocket is down: at most 5 requests per second. */
export const POLL_INTERVAL_MS = 200;

/** Journal entries asked per poll. */
export const POLL_LIMIT = 500;

/** Times one tile is requested again after a transient failure. */
export const MAX_TILE_RETRIES = 3;

/** A snapshot saying "no workpiece" is ignored for this long after the HTTP API reported one (snapshot lag). */
export const SNAPSHOT_GRACE_MS = 1500;

/** A problem shown next to the workpiece panel. */
export type WorkpieceProblem = Pick<ServiceError, 'code' | 'message'>;

/** Tile columns changed since the last `take_updates()` (`null` marks a removed column). */
export interface WorkpieceUpdates {
    /** True when every column was dropped first (reset or delete). */
    is_cleared: boolean;
    /** Changed columns by `u/v` key. */
    columns: Map<string, TileColumn | null>;
}

/** Converts a service error for display. */
function problem(error: ServiceError): WorkpieceProblem {
    return { code: error.code, message: error.message };
}

/**
 * The live workpiece: its summary (from snapshots and HTTP), the decoded tile columns the 3D view draws, the change
 * cursor, and the throttled tile fetching (coalesced, at most `MAX_IN_FLIGHT` requests, one pass every
 * `FETCH_INTERVAL_MS`). Changes arrive over the WebSocket; polling the journal covers a down socket.
 */
export function create_workpiece_tracker(live = false) {
    const summary = shallowRef<WorkpieceSummary | null>(null);
    const last_create = shallowRef<WorkpieceCreate | null>(null);
    /** The stock being edited in the machine builder, for the preview picture. */
    const edited_stock = shallowRef<WorkpieceCreate | null>(null);
    const estimate = shallowRef<WorkpieceEstimate | null>(null);
    const is_estimating = ref(false);
    const is_busy = ref(false);
    const last_problem = shallowRef<WorkpieceProblem | null>(null);
    const revision = ref(0);
    const materials = shallowRef<readonly MaterialView[]>([]);
    const column_count = ref(0);
    const in_flight_count = ref(0);

    let services: Services | null = null;
    let session_id: string | null = null;
    let cursor = 0;
    let known_epoch: number | null = null;
    let generation = 0;
    let estimate_seq = 0;
    let http_summary_at = -Infinity;
    let poll_timer: ReturnType<typeof setInterval> | null = null;
    let is_polling = false;
    let tracking_revision = 0;
    let recovery_revision = 0;
    let recovery: 'journal' | 'tiles' | null = null;
    let deferred_version = 0;
    let deferred_epoch: number | null = null;
    let unsubscribe_changes: (() => void) | null = null;
    let unsubscribe_state: (() => void) | null = null;
    const layers: Map<string, LoadedTile> = new Map();
    const layer_tiles: Map<string, Set<string>> = new Map();
    const columns: Map<string, TileColumn> = new Map();
    const tile_requests = new TileRequestQueue(start_fetch, start_batch_fetch, live);
    const retries: Map<string, number> = new Map();
    let updates: WorkpieceUpdates = { is_cleared: false, columns: new Map() };

    // From the summary, so stock created by `--stock` or another client is placed too.
    const origin_mm = computed<[number, number, number]>(() => summary.value?.origin_in_machine_mm ?? [0, 0, 0]);
    const has_workpiece = computed(() => summary.value !== null);
    const removed_ratio = computed(() => {
        const s = summary.value;
        const total = s === null ? 0 : s.volume_mm3 + s.removed_mm3;
        return total > 0 && s !== null ? s.removed_mm3 / total : 0;
    });

    /** Binds the store to a session; call `stop()` first when switching sessions. */
    function start(value: Services, id: string, initial?: WorkpieceSummary): void {
        stop();
        services = value;
        session_id = id;
        unsubscribe_state = value.ws.on_state(state => {
            update_polling();
            if (state === 'open' && summary.value !== null) recover('journal');
        });
        if (initial) apply_summary(initial, 'snapshot'); else void refresh_summary();
        void load_materials();
    }

    /** Fetches the material table at every start, as the builder may have changed it since; without it the
     * workpiece keeps its stock colour. */
    async function load_materials(): Promise<void> {
        const current = services;
        if (current === null) {
            return;
        }
        const result = await current.workpieces.materials();
        if (result.is_ok && services === current) {
            materials.value = result.value.items;
        }
    }

    /** Fetches the workpiece list once, for a first summary when no snapshot carries one yet. */
    async function refresh_summary(): Promise<void> {
        const current = services;
        const id = session_id;
        if (current === null || id === null) {
            return;
        }
        const result = await current.workpieces.list(id);
        if (result.is_ok && services === current && session_id === id && summary.value === null && result.value.items[0] !== undefined) {
            apply_summary(result.value.items[0], 'http');
        }
    }

    /** Releases timers, subscriptions and every cache. */
    function stop(): void {
        stop_tracking();
        unsubscribe_state?.();
        unsubscribe_state = null;
        services = null;
        session_id = null;
        summary.value = null;
        last_create.value = null;
        // The draft estimate is not session state: the stock form keeps showing it across a restart.
        last_problem.value = null;
    }

    /** Drops the subscription, the timers and the caches of the tracked workpiece. */
    function stop_tracking(): void {
        tracking_revision += 1;
        recovery = null;
        deferred_version = 0;
        deferred_epoch = null;
        is_polling = false;
        unsubscribe_changes?.();
        unsubscribe_changes = null;
        if (poll_timer !== null) {
            clearInterval(poll_timer);
            poll_timer = null;
        }
        clear_caches();
        known_epoch = null;
        cursor = 0;
    }

    /** Forgets every fetched tile and tells the view to drop its geometry. */
    function clear_caches(): void {
        generation += 1;
        tile_requests.clear_pending();
        layers.clear();
        layer_tiles.clear();
        columns.clear();
        retries.clear();
        updates = { is_cleared: true, columns: new Map() };
        column_count.value = 0;
        revision.value += 1;
    }

    /** Accepts the workpiece summary of a snapshot or an HTTP answer; starts, resyncs or ends tracking as needed. */
    function apply_summary(value: WorkpieceSummary | null, source: 'snapshot' | 'http'): void {
        const previous = summary.value;
        if (source === 'http') {
            http_summary_at = Date.now();
        }
        if (value === null) {
            if (previous !== null && (source === 'http' || Date.now() - http_summary_at > SNAPSHOT_GRACE_MS)) {
                summary.value = null;
                last_create.value = null;
                stop_tracking();
            }
            return;
        }
        summary.value = value;
        if (previous === null || previous.id !== value.id) {
            begin_tracking(value);
        } else if (previous.epoch !== value.epoch && value.epoch !== known_epoch) {
            recover('tiles');
        }
    }

    /** Starts the WebSocket subscription and loads the tile list of a newly seen workpiece. */
    function begin_tracking(value: WorkpieceSummary): void {
        stop_tracking();
        const current = services;
        const id = session_id;
        if (current === null || id === null) {
            return;
        }
        unsubscribe_changes = current.ws.subscribe(
            { kind: 'workpiece_changes', session_id: id, workpiece_id: value.id, since: null },
            {
                on_workpiece_changes: message => {
                    if (recovery === null) {
                        handle_changes(message.epoch, message.changes);
                    } else {
                        if (message.epoch !== deferred_epoch) {
                            deferred_epoch = message.epoch;
                            deferred_version = 0;
                            if (known_epoch !== null && message.epoch !== known_epoch) recover('tiles');
                        }
                        for (const change of message.changes) deferred_version = Math.max(deferred_version, change.version);
                    }
                },
                on_gap: gap => recover(gap.reason === 'sequence' ? 'journal' : 'tiles'),
            },
        );
        recover('tiles');
    }

    /** Drops every cached tile and loads the tile list again (reset, import, epoch change, truncated journal). */
    async function resync(): Promise<boolean> {
        clear_caches();
        return load_tile_list();
    }

    /** Loads the allocated Z tiles and queues them all. */
    async function load_tile_list(): Promise<boolean> {
        const current = services;
        const id = session_id;
        const workpiece = summary.value;
        if (current === null || id === null || workpiece === null) {
            return false;
        }
        const wanted = generation;
        const result = await current.workpieces.list_tiles(id, workpiece.id);
        if (wanted !== generation || services !== current) {
            return false;
        }
        if (!result.is_ok) {
            last_problem.value = problem(result.error);
            return false;
        }
        last_problem.value = null;
        known_epoch = result.value.epoch;
        cursor = result.value.version;
        for (const item of result.value.items) {
            enqueue(item.tile);
        }
        return true;
    }

    /** Applies journal entries (WebSocket push or poll): edits and level changes refetch their Z tiles, the rest resyncs. */
    function handle_changes(epoch: number, changes: readonly WorkpieceChangeEntry[]): void {
        if (known_epoch !== null && epoch !== known_epoch) {
            recover('tiles');
            return;
        }
        for (const change of [...changes].sort((a, b) => a.version - b.version)) {
            if (change.version <= cursor) {
                continue;
            }
            // A level change lists the old level's tiles (now 404: removed) and the new ones, like an edit, so the
            // view can geomorph from the old surface instead of dropping everything (plan 12 AR-22).
            if (change.kind !== 'edit' && change.kind !== 'level_change' && change.kind !== 'precision_window_change') {
                recover('tiles');
                return;
            }
            cursor = change.version;
            for (const tile of change.tiles) {
                enqueue(tile);
            }
        }
    }

    /** Queues one tile for refetch (non-Z tiles are not drawn); coalesced with queued and in-flight requests. */
    function enqueue(tile: string): void {
        const id = parse_tile_id(tile);
        if (id === null || id.axis !== 'z') {
            return;
        }
        tile_requests.enqueue(tile);
    }

    /** Requests one tile through the loader (worker or inline). */
    function start_fetch(tile: string): boolean {
        const current = services;
        const id = session_id;
        const workpiece = summary.value;
        if (current === null || id === null || workpiece === null) {
            return false;
        }
        const path = current.workpieces.heightfield_path(id, workpiece.id, tile);
        if (path === null) {
            return false;
        }
        const wanted = generation;
        in_flight_count.value = tile_requests.in_flight;
        void current.heightfields.load(path, layers.get(tile)).then(result => on_loaded(tile, wanted, result)).catch((error: unknown) => {
            console.error('Error in workpiece.ts:start_fetch, tile load failed', error);
            on_loaded(tile, wanted, { is_ok: false, error: { code: 'load_failed', message: String(error), is_retryable: false } });
        });
        return true;
    }

    /** Requests many tiles with one batched read through the loader (the typed service builds the route and body). */
    function start_batch_fetch(tiles: string[]): boolean {
        const [current, id, workpiece, wanted] = [services, session_id, summary.value, generation];
        if (current === null || id === null || workpiece === null) return false;
        in_flight_count.value = tile_requests.in_flight;
        void current.heightfields.load_batch(
            current.workpieces.heightfield_batch_path(id, workpiece.id),
            current.workpieces.heightfield_batch_body(tiles, held_etags(tiles, layers)), tiles,
        ).then(result => on_batch_loaded(tiles, wanted, result)).catch((error: unknown) => {
            console.error('Error in workpiece.ts:start_batch_fetch, batch load failed', error);
            on_batch_loaded(tiles, wanted, { is_ok: false, error: { code: 'load_failed', message: String(error), is_retryable: false } });
        });
        return true;
    }

    /** Takes a finished batched read into the caches: each tile gets the outcome a single read would have given it. */
    function on_batch_loaded(tiles: string[], wanted: number, result: ServiceResult<LoadedBatch>): void {
        tile_requests.complete_batch(tiles);
        in_flight_count.value = tile_requests.in_flight;
        if (wanted !== generation) return;
        for (const [tile, outcome] of tile_outcomes(tiles, result)) {
            if (outcome === null) retries.delete(tile);
            else apply_tile_result(tile, outcome);
        }
    }

    /** Takes a finished tile load into the caches. */
    function on_loaded(tile: string, wanted: number, result: ServiceResult<LoadedTile>): void {
        tile_requests.complete(tile);
        in_flight_count.value = tile_requests.in_flight;
        if (wanted !== generation) return;
        apply_tile_result(tile, result);
    }

    /** Applies the outcome of one tile read (single or from a batch). */
    function apply_tile_result(tile: string, result: ServiceResult<LoadedTile>): void {
        if (result.is_ok) {
            retries.delete(tile);
            if (known_epoch !== null && result.value.epoch !== known_epoch) {
                recover('tiles');
                return;
            }
            const etag = result.value.etag;
            if (etag === null || layers.get(tile)?.etag !== etag) set_layer(tile, result.value);
        } else if (result.error.http_status === 404) {
            retries.delete(tile);
            if (layers.has(tile)) set_layer(tile, null);
        } else if (result.error.http_status === 503 && result.error.code === 'tile_busy') {
            // The simulator is replacing its active publication view. Keep the cached surface until the next read.
            tile_requests.enqueue(tile);
        } else {
            const attempts = (retries.get(tile) ?? 0) + 1;
            retries.set(tile, attempts);
            if (result.error.is_retryable && attempts <= MAX_TILE_RETRIES) {
                tile_requests.enqueue(tile);
            } else {
                last_problem.value = problem(result.error);
            }
        }
    }

    /** Stores (or removes, for `null`) one layer and rebuilds its column. */
    function set_layer(tile: string, value: LoadedTile | null): void {
        const id = parse_tile_id(tile);
        if (id === null) {
            return;
        }
        const key = column_key(id);
        const members = layer_tiles.get(key) ?? new Set<string>();
        if (value === null) {
            layers.delete(tile);
            members.delete(tile);
        } else {
            layers.set(tile, value);
            members.add(tile);
        }
        layer_tiles.set(key, members);
        const loaded = [...members].map(name => layers.get(name)).filter((layer): layer is LoadedTile => layer !== undefined);
        const { u, v } = parse_column_key(key);
        const column = combine_layers(u, v, loaded);
        if (column === null) {
            columns.delete(key);
            layer_tiles.delete(key);
        } else {
            columns.set(key, column);
        }
        updates.columns.set(key, column);
        column_count.value = columns.size;
        revision.value += 1;
    }

    /** Starts or stops journal polling according to the socket state. */
    function update_polling(): void {
        const should_poll = services !== null && summary.value !== null
            && (services.ws.connection_state !== 'open' || recovery !== null);
        if (should_poll && poll_timer === null) {
            poll_timer = setInterval(() => void poll_once(), POLL_INTERVAL_MS);
        } else if (!should_poll && poll_timer !== null) {
            clearInterval(poll_timer);
            poll_timer = null;
        }
    }

    /** Separates journal recovery from newer push notifications until the cursor catches up. */
    function recover(kind: 'journal' | 'tiles'): void {
        recovery_revision += 1;
        if (recovery !== 'tiles') recovery = kind;
        update_polling();
        void poll_once();
    }

    /** Re-reads the current workpiece tile inventory after WebGL restores its context. */
    function refresh_tiles(): void {
        if (summary.value !== null) recover('tiles');
    }

    /** Repairs from the journal, using the tile inventory when the journal cannot supply a complete history. */
    async function poll_once(): Promise<void> {
        const current = services;
        const id = session_id;
        const workpiece = summary.value;
        if (is_polling || current === null || id === null || workpiece === null) return;
        if (known_epoch === null && recovery === null) return;
        is_polling = true;
        const wanted = tracking_revision;
        const revision = recovery_revision;
        try {
            let recovered = false;
            if (recovery === 'tiles' || known_epoch === null) {
                recovered = await resync();
            } else {
                const result = await current.workpieces.get_journal(id, workpiece.id, cursor, POLL_LIMIT);
                if (tracking_revision !== wanted || !result.is_ok) return;
                if (!result.value.is_complete || result.value.epoch !== known_epoch) {
                    recovered = await resync();
                } else {
                    handle_changes(result.value.epoch, result.value.changes);
                    recovered = cursor >= result.value.version;
                }
            }
            if (recovered && tracking_revision === wanted && recovery_revision === revision) {
                if (deferred_epoch !== null && deferred_epoch !== known_epoch) {
                    recovery = 'tiles';
                } else if (cursor < deferred_version) {
                    recovery = 'journal';
                } else {
                    recovery = null;
                    deferred_version = 0;
                    deferred_epoch = null;
                }
            }
        } finally {
            if (tracking_revision === wanted) {
                is_polling = false;
                update_polling();
            }
        }
    }

    /** Runs one workpiece command, at most one at a time, and shows its failure. */
    async function command<T>(run: (current: Services, id: string) => Promise<ServiceResult<T>>): Promise<ServiceResult<T> | null> {
        const current = services;
        const id = session_id;
        if (current === null || id === null || is_busy.value) {
            return null;
        }
        is_busy.value = true;
        try {
            const result = await run(current, id);
            last_problem.value = result.is_ok ? null : problem(result.error);
            return result;
        } finally {
            is_busy.value = false;
        }
    }

    /** Creates stock; remembers the request (the form starts from it next time). */
    async function create(body: WorkpieceCreate, mesh: File | null = null): Promise<boolean> {
        const result = await command((current, id) => current.workpieces.create(id, body, mesh));
        if (result === null || !result.is_ok) {
            return false;
        }
        last_create.value = body;
        apply_summary(result.value, 'http');
        return true;
    }

    /** Resets the workpiece to its initial stock. */
    async function reset(): Promise<boolean> {
        const workpiece = summary.value;
        if (workpiece === null) {
            return false;
        }
        const result = await command((current, id) => current.workpieces.reset(id, workpiece.id));
        if (result === null || !result.is_ok) {
            return false;
        }
        const is_same_epoch = result.value.epoch === workpiece.epoch;
        apply_summary(result.value, 'http');
        if (is_same_epoch) {
            await resync();
        }
        return true;
    }

    /** Takes the loose piece around a point (workpiece frame, mm) out of the stock. */
    async function remove_body(seed_mm: [number, number, number]): Promise<boolean> {
        const workpiece = summary.value;
        if (workpiece === null) return false;
        const result = await command((current, id) => current.workpieces.remove_body(id, workpiece.id, seed_mm));
        return result !== null && result.is_ok;
    }

    /** Deletes the stock. */
    async function remove(): Promise<boolean> {
        const workpiece = summary.value;
        if (workpiece === null) {
            return false;
        }
        const result = await command((current, id) => current.workpieces.remove(id, workpiece.id));
        if (result === null || !result.is_ok) {
            return false;
        }
        apply_summary(null, 'http');
        return true;
    }

    /** Asks the server what a draft stock would cost (no session needed: `unbound` serves then); stale answers are dropped. */
    async function request_estimate(
        draft: WorkpieceCreate, unbound: Services | null = null, mesh: File | null = null,
    ): Promise<void> {
        const current = services ?? unbound;
        if (current === null) {
            return;
        }
        estimate_seq += 1;
        const wanted = estimate_seq;
        is_estimating.value = true;
        const result = await current.workpieces.estimate(draft, undefined, mesh);
        if (wanted !== estimate_seq) {
            return;
        }
        is_estimating.value = false;
        if (result.is_ok) {
            estimate.value = result.value;
        } else {
            estimate.value = null;
            last_problem.value = problem(result.error);
        }
    }

    /** Download link of an export of the live workpiece, or null without one. */
    function export_url(format: ExportFormat): string | null {
        const workpiece = summary.value;
        if (services === null || session_id === null || workpiece === null) {
            return null;
        }
        return services.workpieces.export_url(session_id, workpiece.id, format);
    }

    /** Returns the column changes since the last call (the 3D view applies them in place). */
    function take_updates(): WorkpieceUpdates {
        const taken = updates;
        updates = { is_cleared: false, columns: new Map() };
        return taken;
    }

    /** The merged column at `u/v`, for tests and diagnostics. */
    function get_column(key: string): TileColumn | undefined {
        return columns.get(key);
    }

    /** Tiles queued or in flight (tests and diagnostics). */
    function queued_count(): number {
        return tile_requests.size;
    }
    return {
        summary, materials, last_create, edited_stock, estimate, is_estimating, is_busy, last_problem, revision, column_count, in_flight_count,
        origin_mm, has_workpiece, removed_ratio,
        start, stop, apply_summary, create, reset, remove, remove_body, request_estimate, export_url, take_updates, get_column,
        queued_count, handle_changes, refresh_tiles,
        display_version: (): number | null => recovery === null && known_epoch !== null && tile_requests.size === 0 ? cursor : null,
    };
}
export const use_workpiece_store = defineStore('workpiece', () => create_workpiece_tracker());
