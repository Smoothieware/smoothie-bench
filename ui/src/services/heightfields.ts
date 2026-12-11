// Ours
import { decode_heightfield } from '../format/heightfield';
import type { ApiService } from './ApiService';
import type { DiagnosticsService } from './diagnostics_service';
import { batch_request, decode_tile_batch, loaded_tile } from '../format/tile_batch';
import type { HeightfieldRequest, HeightfieldResponse, LoadedBatch, LoadedTile, WorkerLike } from './heightfield_protocol';
import { CLIENT_ERROR_CODES, fail, ok } from './result';
import type { ServiceResult } from './result';

/** Fetches and decodes heightfields; the path is relative to the API base (`/sessions/...`). */
export interface HeightfieldLoader {
    /** Loads one tile. Never rejects: failures are results. */
    load(path: string, cached?: LoadedTile): Promise<ServiceResult<LoadedTile>>;
    /**
     * Loads many tiles with one batched request: `path` and `body` come from the workpiece service. Never rejects:
     * a failed request is a result; per-tile outcomes are in the returned lists.
     */
    load_batch(path: string, body: unknown, requested: readonly string[]): Promise<ServiceResult<LoadedBatch>>;
    /** Releases the worker, if any; pending loads fail with `aborted`. */
    dispose(): void;
}

/** Loads on the calling thread (tests, and browsers without module workers). */
export class SyncHeightfieldLoader implements HeightfieldLoader {
    private readonly api: ApiService;

    /** Creates the loader over the HTTP client. */
    public constructor(api: ApiService) {
        this.api = api;
    }

    /** Fetches then decodes in the same thread. */
    public async load(path: string): Promise<ServiceResult<LoadedTile>> {
        const body = await this.api.request_bytes(path);
        if (!body.is_ok) {
            return body;
        }
        const decoded = decode_heightfield(body.value.bytes);
        if (!decoded.is_ok) {
            return decoded;
        }
        return ok(loaded_tile(decoded.value, body.value.etag));
    }

    /** POSTs the batch and decodes every part in the same thread. */
    public async load_batch(path: string, body: unknown, requested: readonly string[]): Promise<ServiceResult<LoadedBatch>> {
        const answer = await this.api.post_bytes({ path, body, accept: 'multipart/mixed' });
        return answer.is_ok ? decode_tile_batch(answer.value.bytes, answer.value.content_type ?? null, requested) : answer;
    }

    /** Nothing to release. */
    public dispose(): void {
        // no resources
    }
}

/** A resolver waiting for one worker answer. */
type Pending = (response: HeightfieldResponse) => void;

/** Loads in a Web Worker: the worker fetches, decodes and transfers the arrays back. */
export class WorkerHeightfieldLoader implements HeightfieldLoader {
    private readonly worker: WorkerLike;
    private readonly url_for: (path: string) => string;
    private readonly pending: Map<number, Pending> = new Map();
    private next_id = 1;

    /** Creates the loader; `url_for` turns an API path into the URL the worker fetches. */
    public constructor(worker: WorkerLike, url_for: (path: string) => string, diagnostics?: DiagnosticsService) {
        this.worker = worker;
        this.url_for = url_for;
        worker.onmessage = event => {
            if (event.data.is_ok && ('tile' in event.data || 'batch' in event.data) && event.data.decode_ms !== undefined) diagnostics?.worker_decode(event.data.decode_ms);
            const resolve = this.pending.get(event.data.id);
            if (resolve !== undefined) {
                this.pending.delete(event.data.id);
                resolve(event.data);
            }
        };
        worker.onerror = event => {
            if (diagnostics === undefined) console.error('Error in heightfields.ts:WorkerHeightfieldLoader, the worker crashed', event.message);
            else diagnostics.error('heightfields.ts:WorkerHeightfieldLoader', event.message);
            this.fail_all('the heightfield worker crashed');
        };
    }

    /** Posts one request and waits for its answer. */
    public load(path: string, cached?: LoadedTile): Promise<ServiceResult<LoadedTile>> {
        const id = this.next_id;
        this.next_id += 1;
        return new Promise(resolve => {
            const request: HeightfieldRequest = { id, url: this.url_for(path) };
            const etag = cached?.etag;
            if (etag != null) request.if_none_match = etag;
            this.pending.set(id, response => {
                if (!response.is_ok) resolve(fail(response.error));
                else if ('tile' in response) resolve(ok(response.tile));
                else if ('batch' in response) resolve(fail({ code: 'tile_decode_failed', message: 'A batch answered a single read', is_retryable: true }));
                else if (cached !== undefined) resolve(ok(cached));
                else resolve(fail({ code: 'tile_decode_failed', message: 'A tile was unchanged without a cached value', is_retryable: true }));
            });
            try {
                this.worker.postMessage(request);
            } catch (error: unknown) {
                this.pending.delete(id);
                resolve(fail({ code: CLIENT_ERROR_CODES.aborted, message: String(error), is_retryable: false }));
            }
        });
    }

    /** Posts one batched read to the worker and waits for the decoded tiles. */
    public load_batch(path: string, body: unknown): Promise<ServiceResult<LoadedBatch>> {
        const id = this.next_id;
        this.next_id += 1;
        return new Promise(resolve => {
            this.pending.set(id, response => {
                if (!response.is_ok) resolve(fail(response.error));
                else if ('batch' in response) resolve(ok(response.batch));
                else resolve(fail({ code: 'tile_decode_failed', message: 'A single read answered a batch', is_retryable: true }));
            });
            try {
                this.worker.postMessage(batch_request(id, this.url_for(path), body));
            } catch (error: unknown) {
                this.pending.delete(id);
                resolve(fail({ code: CLIENT_ERROR_CODES.aborted, message: String(error), is_retryable: false }));
            }
        });
    }

    /** Stops the worker and fails every pending load. */
    public dispose(): void {
        this.worker.terminate();
        this.fail_all('the heightfield worker was stopped');
    }

    /** Resolves every pending load as failed. */
    private fail_all(message: string): void {
        const waiting = [...this.pending.entries()];
        this.pending.clear();
        for (const [id, resolve] of waiting) {
            resolve({ id, is_ok: false, error: { code: CLIENT_ERROR_CODES.aborted, message, is_retryable: false } });
        }
    }
}
