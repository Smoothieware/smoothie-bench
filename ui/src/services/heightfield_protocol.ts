// Ours
import type { ServiceError } from './result';

/** One decoded heightfield tile as the store and the 3D view use it (arrays are transferable). */
export interface LoadedTile {
    /** Samples along u. */
    width: number;
    /** Samples along v. */
    height: number;
    /** Tile level. */
    level: number;
    /** Epoch. */
    epoch: number;
    /** Tile version. */
    version: number;
    /** Sample spacing, mm. */
    pitch_mm: number;
    /** Part-frame X of the first sample, mm. */
    origin_x_mm: number;
    /** Part-frame Y of the first sample, mm. */
    origin_y_mm: number;
    /** Top surface per sample, NaN where there is no material. */
    top: Float32Array;
    /** Bottom surface per sample, NaN when unknown. */
    bottom: Float32Array;
    /** `MaterialId` byte of the top surface per sample (0: none); absent when the heightfield carries none. */
    material?: Uint8Array;
    /** `ETag` header of the response. */
    etag: string | null;
}

/** Main thread to worker: fetch and decode one heightfield, or a batch of them with `batch_body`. */
export interface HeightfieldRequest {
    /** Correlation id. */
    id: number;
    /** URL to fetch (absolute path on the page's origin). */
    url: string;
    /** ETag for the exact tile already retained in the main thread. */
    if_none_match?: string;
    /** JSON text to POST to `url` (the batched tile read); the answer is a multipart body. */
    batch_body?: string;
}

/** The decoded answer of one batched read. */
export interface LoadedBatch {
    /** Tiles that were sent, by tile id. */
    tiles: [string, LoadedTile][];
    /** Tile ids whose cached copy is still current. */
    unchanged: string[];
    /** Tile ids the server no longer has. */
    missing: string[];
    /** Tile ids the server could not read just now (retry soon). */
    busy: string[];
    /** Tile ids that came back unreadable. */
    failed: string[];
}

/** Worker to main thread: the decoded tile or the reason it failed. */
export type HeightfieldResponse =
    | { id: number; is_ok: true; tile: LoadedTile; decode_ms?: number }
    | { id: number; is_ok: true; batch: LoadedBatch; decode_ms?: number }
    | { id: number; is_ok: true; is_unchanged: true }
    | { id: number; is_ok: false; error: ServiceError };

/** The part of a `Worker` the loader uses (tests pass a fake). */
export interface WorkerLike {
    /** Result handler. */
    onmessage: ((event: MessageEvent<HeightfieldResponse>) => void) | null;
    /** Crash handler. */
    onerror: ((event: ErrorEvent) => void) | null;
    /** Sends a request. */
    postMessage(message: HeightfieldRequest): void;
    /** Stops the worker. */
    terminate(): void;
}
