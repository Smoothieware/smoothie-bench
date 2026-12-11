// External
import { describe, expect, it } from 'vitest';

// Ours
import { parse_multipart } from '../format/multipart';
import { decode_tile_batch, tile_of_location } from '../format/tile_batch';
import type { ApiService } from '../services/ApiService';
import { SyncHeightfieldLoader, WorkerHeightfieldLoader } from '../services/heightfields';
import type { HeightfieldRequest, HeightfieldResponse, LoadedBatch, WorkerLike } from '../services/heightfield_protocol';
import { WorkpieceService } from '../services/WorkpieceService';
import { make_sbhf } from './fixtures';

const BOUNDARY = 'smoothie-bench-test-1';
const CONTENT_TYPE = `multipart/mixed; boundary=${BOUNDARY}`;

/** SYNTHETIC multipart body laid out like `tile_batch.rs`: one part per tile, then the JSON summary. */
function batch_body(parts: { tile: string; bytes: ArrayBuffer; etag: string }[], summary: object): ArrayBuffer {
    const encoder = new TextEncoder();
    const chunks: Uint8Array[] = [];
    for (const part of parts) {
        chunks.push(encoder.encode(`--${BOUNDARY}\r\nContent-Type: application/octet-stream\r\nContent-Location: /api/v1/sessions/s/workpieces/w/tiles/${part.tile}/heightfield\r\nETag: ${part.etag}\r\nContent-Length: ${part.bytes.byteLength}\r\n\r\n`));
        chunks.push(new Uint8Array(part.bytes), encoder.encode('\r\n'));
    }
    chunks.push(encoder.encode(`--${BOUNDARY}\r\nContent-Type: application/json\r\n\r\n${JSON.stringify(summary)}\r\n--${BOUNDARY}--\r\n`));
    const out = new Uint8Array(chunks.reduce((sum, chunk) => sum + chunk.length, 0));
    let at = 0;
    for (const chunk of chunks) { out.set(chunk, at); at += chunk.length; }
    return out.buffer;
}

const field = (height: number, level = 0): ArrayBuffer => make_sbhf({ width: 2, height: 1, top: [height, height], level });

describe('multipart parsing', () => {
    it('reads parts by length even when the payload contains the boundary text, and rejects truncation', () => {
        const tricky = new TextEncoder().encode(`\r\n--${BOUNDARY}\r\nlooks like a boundary`).buffer;
        const body = batch_body([{ tile: 'z/0/0/0/0', bytes: tricky, etag: '"a"' }], { unchanged: [], missing: [] });
        const parsed = parse_multipart(new Uint8Array(body), BOUNDARY);
        expect(parsed.is_ok && parsed.value).toHaveLength(2);
        expect(parsed.is_ok && parsed.value[0]?.body.byteLength).toBe(tricky.byteLength);
        expect(parsed.is_ok && parsed.value[0]?.headers.get('etag')).toBe('"a"');
        const cut = parse_multipart(new Uint8Array(body, 0, 150), BOUNDARY);
        expect(cut.is_ok).toBe(false);
        expect(parse_multipart(new Uint8Array(4), BOUNDARY).is_ok).toBe(false);
    });
});

describe('batched tile decoding', () => {
    it('sorts every requested tile into decoded, unchanged, missing, busy or failed', () => {
        const requested = ['z/0/0/0/0', 'z/0/1/0/0', 'z/0/2/0/0', 'z/0/3/0/0', 'z/0/4/0/0', 'z/0/5/0/0'];
        const body = batch_body([
            { tile: requested[0] ?? '', bytes: field(4), etag: '"e1"' },
            { tile: requested[5] ?? '', bytes: new ArrayBuffer(8), etag: '"bad"' },
        ], { unchanged: [requested[1]], missing: [requested[2]], busy: [requested[3]] });
        const decoded = decode_tile_batch(body, CONTENT_TYPE, requested);
        expect(decoded.is_ok).toBe(true);
        if (!decoded.is_ok) return;
        expect(decoded.value.tiles.map(([name, tile]) => [name, tile.etag, tile.top[0]])).toEqual([['z/0/0/0/0', '"e1"', 4]]);
        expect(decoded.value).toMatchObject({ unchanged: [requested[1]], missing: [requested[2]], busy: [requested[3]] });
        expect([...decoded.value.failed].sort()).toEqual([requested[4], requested[5]].sort());
    });

    it('fails a body without a boundary as a retryable error', () => {
        const decoded = decode_tile_batch(new ArrayBuffer(4), 'text/plain', []);
        expect(decoded.is_ok ? null : decoded.error.is_retryable).toBe(true);
    });

    it('reads the tile id of a part location', () => {
        expect(tile_of_location('/api/v1/sessions/s/workpieces/w/tiles/z/-1/3/4/0/heightfield')).toBe('z/-1/3/4/0');
        expect(tile_of_location('/api/v1/other')).toBeNull();
        expect(tile_of_location(undefined)).toBeNull();
    });
});

describe('batched heightfield loaders and the typed service route', () => {
    it('builds the route and body in the service, never in a component', () => {
        const service = new WorkpieceService({} as ApiService);
        expect(service.heightfield_batch_path('live', 'wp 1')).toBe('/sessions/live/workpieces/wp%201/tiles:batch');
        expect(service.heightfield_batch_body(['z/0/0/0/0'], { 'z/0/0/0/0': '"e"' })).toEqual({
            tiles: ['z/0/0/0/0'], if_none_match: { 'z/0/0/0/0': '"e"' }, representation: 'heightfield',
        });
    });

    it('posts the batch through the API client and decodes it on the calling thread', async () => {
        const posted: { path: string; body: unknown; accept: string }[] = [];
        const bytes = batch_body([{ tile: 'z/0/0/0/0', bytes: field(2), etag: '"x"' }], { unchanged: [], missing: [] });
        const api = {
            post_bytes: (options: { path: string; body: unknown; accept: string }) => {
                posted.push(options);
                return Promise.resolve({ is_ok: true as const, value: { bytes, etag: null, content_type: CONTENT_TYPE } });
            },
        } as unknown as ApiService;
        const result = await new SyncHeightfieldLoader(api).load_batch('/p', { tiles: ['z/0/0/0/0'] }, ['z/0/0/0/0']);
        expect(posted).toEqual([{ path: '/p', body: { tiles: ['z/0/0/0/0'] }, accept: 'multipart/mixed' }]);
        expect(result.is_ok && result.value.tiles[0]?.[0]).toBe('z/0/0/0/0');
    });

    it('sends the batch to the worker as one JSON request and returns its decoded tiles', async () => {
        const posted: HeightfieldRequest[] = [];
        const worker: WorkerLike = { onmessage: null, onerror: null, terminate: () => undefined, postMessage: request => { posted.push(request); } };
        const loader = new WorkerHeightfieldLoader(worker, path => `/api/v1${path}`);
        const pending = loader.load_batch('/b', { tiles: ['z/0/0/0/0'], representation: 'heightfield' });
        expect(posted).toHaveLength(1);
        expect(posted[0]?.url).toBe('/api/v1/b');
        expect(JSON.parse(posted[0]?.batch_body ?? '{}')).toEqual({ tiles: ['z/0/0/0/0'], representation: 'heightfield' });
        const batch: LoadedBatch = { tiles: [], unchanged: ['z/0/0/0/0'], missing: [], busy: [], failed: [] };
        worker.onmessage?.({ data: { id: posted[0]?.id ?? 0, is_ok: true, batch } satisfies HeightfieldResponse } as MessageEvent<HeightfieldResponse>);
        const result = await pending;
        expect(result.is_ok && result.value.unchanged).toEqual(['z/0/0/0/0']);
        loader.dispose();
    });
});
