// Ours
import type { HeightfieldRequest, LoadedBatch, LoadedTile } from '../services/heightfield_protocol';
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';
import { decode_heightfield } from './heightfield';
import type { Heightfield } from './heightfield';
import { multipart_boundary, parse_multipart } from './multipart';

/** Converts a decoded heightfield and the entity tag of its part to the tile the store keeps. */
export function loaded_tile(field: Heightfield, etag: string | null): LoadedTile {
    return {
        width: field.width, height: field.height, level: field.level, epoch: field.epoch, version: field.version,
        pitch_mm: field.pitch_mm, origin_x_mm: field.origin_x_mm, origin_y_mm: field.origin_y_mm,
        top: field.top, bottom: field.bottom, material: field.material, etag,
    };
}

/** The tile id of a part's `Content-Location` (`.../tiles/z/L/U/V/W/heightfield`), or `null`. */
export function tile_of_location(location: string | undefined): string | null {
    const match = /\/tiles\/([xyz]\/-?\d+\/\d+\/\d+\/\d+)\/heightfield$/.exec(location ?? '');
    return match?.[1] ?? null;
}

/** The trailing JSON part of a batch answer. */
interface BatchSummary {
    unchanged?: string[];
    missing?: string[];
    busy?: string[];
}

function strings(value: unknown): string[] {
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];
}

/**
 * Turns the multipart answer of `tiles:batch` into decoded tiles. Every requested tile ends up in exactly one list:
 * a decoded tile, `unchanged`, `missing`, `busy`, or `failed` when the server sent nothing usable for it.
 */
export function decode_tile_batch(
    bytes: ArrayBuffer, content_type: string | null, requested: readonly string[],
): ServiceResult<LoadedBatch> {
    const boundary = multipart_boundary(content_type);
    if (boundary === null) {
        return fail({ code: 'multipart_malformed', message: 'the batch answer has no boundary', is_retryable: true });
    }
    const parts = parse_multipart(new Uint8Array(bytes), boundary);
    if (!parts.is_ok) return fail({ ...parts.error, is_retryable: true });
    const batch: LoadedBatch = { tiles: [], unchanged: [], missing: [], busy: [], failed: [] };
    const seen = new Set<string>();
    for (const part of parts.value) {
        const media = part.headers.get('content-type') ?? '';
        if (media.startsWith('application/json')) {
            try {
                const summary = JSON.parse(new TextDecoder().decode(part.body)) as BatchSummary;
                batch.unchanged.push(...strings(summary.unchanged));
                batch.missing.push(...strings(summary.missing));
                batch.busy.push(...strings(summary.busy));
            } catch {
                return fail({ code: 'multipart_malformed', message: 'the batch summary is not JSON', is_retryable: true });
            }
            continue;
        }
        const tile = tile_of_location(part.headers.get('content-location'));
        if (tile === null) continue;
        const decoded = decode_heightfield(part.body);
        seen.add(tile);
        if (decoded.is_ok) batch.tiles.push([tile, loaded_tile(decoded.value, part.headers.get('etag') ?? null)]);
        else batch.failed.push(tile);
    }
    const answered = new Set<string>([...seen, ...batch.unchanged, ...batch.missing, ...batch.busy]);
    for (const tile of requested) {
        if (!answered.has(tile)) batch.failed.push(tile);
    }
    return ok(batch);
}

/** Transferable buffers of a decoded batch (the worker hands them over without copying). */
export function batch_buffers(batch: LoadedBatch): ArrayBuffer[] {
    const out: ArrayBuffer[] = [];
    for (const [, tile] of batch.tiles) {
        out.push(tile.top.buffer as ArrayBuffer, tile.bottom.buffer as ArrayBuffer);
        if (tile.material !== undefined) out.push(tile.material.buffer as ArrayBuffer);
    }
    return out;
}

/** The request the batch loaders send: kept here so both loaders build it the same way. */
export function batch_request(id: number, url: string, body: unknown): HeightfieldRequest {
    return { id, url, batch_body: JSON.stringify(body) };
}
