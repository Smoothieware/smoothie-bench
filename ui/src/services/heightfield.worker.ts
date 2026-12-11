// Ours
import { decode_heightfield } from '../format/heightfield';
import { batch_buffers, decode_tile_batch } from '../format/tile_batch';
import { is_api_error_body } from './guards';
import type { HeightfieldRequest, HeightfieldResponse, LoadedTile } from './heightfield_protocol';
import { CLIENT_ERROR_CODES } from './result';

/** The worker global scope (the DOM lib types `self` as a `Window`; only these members are used). */
interface WorkerScope {
    /** Request handler. */
    onmessage: ((event: MessageEvent<HeightfieldRequest>) => void) | null;
    /** Sends a response, transferring the arrays. */
    postMessage(message: HeightfieldResponse, transfer: ArrayBuffer[]): void;
}

const scope = self as unknown as WorkerScope;

/** POSTs one batched tile read and decodes every part; failures become typed responses, never exceptions. */
async function handle_batch(request: HeightfieldRequest, requested: readonly string[]): Promise<HeightfieldResponse> {
    let response: Response;
    try {
        response = await fetch(request.url, {
            method: 'POST', cache: 'no-store', body: request.batch_body,
            headers: { Accept: 'multipart/mixed', 'Content-Type': 'application/json' },
        });
    } catch (error: unknown) {
        return {
            id: request.id, is_ok: false,
            error: { code: CLIENT_ERROR_CODES.network_unreachable, message: String(error), is_retryable: true },
        };
    }
    if (!response.ok) {
        const is_retryable = response.status === 502 || response.status === 503 || response.status === 504;
        const body: unknown = await response.json().catch(() => undefined);
        const error = is_api_error_body(body) ? body : { code: `http_${response.status}`, message: `HTTP ${response.status}` };
        return { id: request.id, is_ok: false, error: { code: error.code, message: error.message, is_retryable, http_status: response.status } };
    }
    const bytes = await response.arrayBuffer();
    const decode_started = performance.now();
    const decoded = decode_tile_batch(bytes, response.headers.get('Content-Type'), requested);
    const decode_ms = performance.now() - decode_started;
    return decoded.is_ok ? { id: request.id, is_ok: true, batch: decoded.value, decode_ms } : { id: request.id, is_ok: false, error: decoded.error };
}

/** Fetches and decodes one heightfield; failures become typed responses, never exceptions. */
async function handle(request: HeightfieldRequest): Promise<HeightfieldResponse> {
    let response: Response;
    try {
        const headers = new Headers({ Accept: 'application/octet-stream' });
        if (request.if_none_match !== undefined) headers.set('If-None-Match', request.if_none_match);
        response = await fetch(request.url, { headers, cache: 'no-store' });
    } catch (error: unknown) {
        return {
            id: request.id,
            is_ok: false,
            error: { code: CLIENT_ERROR_CODES.network_unreachable, message: String(error), is_retryable: true },
        };
    }
    if (response.status === 304 && request.if_none_match !== undefined) {
        return { id: request.id, is_ok: true, is_unchanged: true };
    }
    if (!response.ok) {
        const is_retryable = response.status === 502 || response.status === 503 || response.status === 504;
        const body: unknown = await response.json().catch(() => undefined);
        const error = is_api_error_body(body) ? body : { code: `http_${response.status}`, message: `HTTP ${response.status}` };
        return {
            id: request.id,
            is_ok: false,
            error: { code: error.code, message: error.message, is_retryable, http_status: response.status },
        };
    }
    const bytes = await response.arrayBuffer();
    const decode_started = performance.now();
    const decoded = decode_heightfield(bytes);
    const decode_ms = performance.now() - decode_started;
    if (!decoded.is_ok) {
        return { id: request.id, is_ok: false, error: decoded.error };
    }
    const field = decoded.value;
    const tile: LoadedTile = {
        width: field.width,
        height: field.height,
        level: field.level,
        epoch: field.epoch,
        version: field.version,
        pitch_mm: field.pitch_mm,
        origin_x_mm: field.origin_x_mm,
        origin_y_mm: field.origin_y_mm,
        top: field.top,
        bottom: field.bottom,
        material: field.material,
        etag: response.headers.get('ETag'),
    };
    return { id: request.id, is_ok: true, tile, decode_ms };
}

scope.onmessage = (event: MessageEvent<HeightfieldRequest>): void => {
    const batch_tiles = event.data.batch_body === undefined ? null : (JSON.parse(event.data.batch_body) as { tiles: string[] }).tiles;
    void (batch_tiles === null ? handle(event.data) : handle_batch(event.data, batch_tiles)).then(result => {
        const transfer = result.is_ok && 'batch' in result ? batch_buffers(result.batch) : result.is_ok && 'tile' in result ? [result.tile.top.buffer as ArrayBuffer, result.tile.bottom.buffer as ArrayBuffer, ...(result.tile.material === undefined ? [] : [result.tile.material.buffer as ArrayBuffer])] : [];
        scope.postMessage(result, transfer);
    }).catch((error: unknown) => {
        console.error('Error in heightfield.worker.ts:onmessage, request failed', error);
        scope.postMessage({
            id: event.data.id, is_ok: false,
            error: { code: CLIENT_ERROR_CODES.network_unreachable, message: String(error), is_retryable: true },
        }, []);
    });
};
