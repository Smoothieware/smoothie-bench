// Ours
import { DexieModelBakeStore, type ModelBakeStore } from '../../persistence/model_bake_store';
import { take_model_bakes } from '../../workshop/early_reads';
import { MODEL_TEMPLATES } from './item_visual';
import { connect_mount_bakes, release_mount_bakes, type MountBakes } from './control_mount';
import type { TemplateBakes } from './model_templates';
import { is_baked_tree, text_key } from './model_bake';

/**
 * Connects the room to the models and control placements stored by earlier visits: item models restore from their
 * stored bake instead of being generated, and the costly search for where a machine's signal tower and operator box go
 * is skipped. Each restored thing is built or searched again in idle time; when the code changed it is replaced, saved
 * again and the room rebuilt once through `stale`. With no IndexedDB (tests, private modes) nothing is connected.
 */

/** How long after connecting before checks and saves start (a warm room is fully built by then). */
const AFTER_LOAD_MS = 4000;
/** How long a check waits again when the player is busy. */
const BUSY_RETRY_MS = 1000;

/** What the room lends: idle scheduling and a rebuild request. */
export interface BakeHost {
    /** Runs a job in idle time; the same key replaces a waiting job. */
    later(key: string, job: () => void): void;
    /** Something restored no longer matched its code: rebuild the room. */
    stale(): void;
    /** True while the player is in the middle of a gesture: checks wait (one is a 0.1 s task). */
    busy(): boolean;
}

/**
 * Starts using stored models for one room and returns the function that stops it.
 *
 * @param host The room's idle work and rebuild request.
 * @param store Where bakes are kept (tests pass their own).
 * @param read The stored bakes, if a read already started (by default the read app start began, else a new one).
 */
export function connect_model_bakes(host: BakeHost, store: ModelBakeStore | null = default_store(), read?: Promise<Map<string, unknown>>): () => void {
    if (store === null) return () => undefined;
    const stored = new Map<string, unknown>();
    let is_connected = true;
    void (read ?? take_model_bakes() ?? store.load_all()).then(rows => { if (is_connected) for (const [key, data] of rows) if (!stored.has(key)) stored.set(key, data); });
    // Checks and saves wait until the room has loaded, so they never delay the machines' full models.
    const timers = new Set<ReturnType<typeof setTimeout>>();
    const later = (key: string, job: () => void, delay_ms = AFTER_LOAD_MS): void => {
        const timer = setTimeout(() => {
            timers.delete(timer);
            if (is_connected) host.later(key, () => { if (host.busy()) later(key, job, BUSY_RETRY_MS); else job(); });
        }, delay_ms);
        timers.add(timer);
    };
    const save = (key: string, data: unknown): void => {
        stored.set(key, data);
        void store.save(key, data);
    };
    const templates: TemplateBakes = {
        stored: key => { const data = stored.get(template_key(key)); return is_baked_tree(data) ? data : undefined; },
        save: (key, baked) => save(template_key(key), baked),
        later: (key, job) => later(key, job),
        stale: host.stale,
    };
    const mounts: MountBakes = { stored: key => stored.get(`mount:${key}`), save: (key, data) => save(`mount:${key}`, data), later: (key, job) => later(key, job), stale: host.stale };
    MODEL_TEMPLATES.connect(templates);
    connect_mount_bakes(mounts);
    return () => {
        is_connected = false;
        timers.forEach(clearTimeout);
        MODEL_TEMPLATES.release(templates);
        release_mount_bakes(mounts);
    };
}

/** The stored key of an item template (its source text can be long). */
function template_key(key: string): string { return `template:${text_key(key)}`; }

/** The browser's store, or null without IndexedDB. */
function default_store(): ModelBakeStore | null {
    return typeof indexedDB === 'undefined' ? null : new DexieModelBakeStore();
}
