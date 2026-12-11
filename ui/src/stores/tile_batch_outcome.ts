// Ours
import type { LoadedBatch, LoadedTile } from '../services/heightfield_protocol';
import { ok } from '../services/result';
import type { ServiceResult } from '../services/result';

const NOT_FOUND: ServiceResult<LoadedTile> = { is_ok: false, error: { code: 'tile_not_found', message: 'tile not found', is_retryable: false, http_status: 404 } };
const BUSY: ServiceResult<LoadedTile> = { is_ok: false, error: { code: 'tile_busy', message: 'tile busy', is_retryable: true, http_status: 503 } };
const FAILED: ServiceResult<LoadedTile> = { is_ok: false, error: { code: 'tile_decode_failed', message: 'a batched tile could not be read', is_retryable: true } };

/** The entity tags of the tiles already held, for the batch's `if_none_match`. */
export function held_etags(tiles: readonly string[], held: ReadonlyMap<string, LoadedTile>): Record<string, string> {
    const etags: Record<string, string> = {};
    for (const tile of tiles) {
        const etag = held.get(tile)?.etag;
        if (etag != null) etags[tile] = etag;
    }
    return etags;
}

/**
 * The outcome a single read would have given each requested tile: its decoded tile, a 404, a 503 busy, a retryable
 * decode failure, or `null` when the copy already held is still current. A failed request fails every tile alike.
 */
export function tile_outcomes(
    tiles: readonly string[], result: ServiceResult<LoadedBatch>,
): Array<[string, ServiceResult<LoadedTile> | null]> {
    return tiles.map(tile => {
        if (!result.is_ok) return [tile, result];
        const loaded = result.value.tiles.find(([name]) => name === tile);
        if (loaded !== undefined) return [tile, ok(loaded[1])];
        if (result.value.unchanged.includes(tile)) return [tile, null];
        if (result.value.missing.includes(tile)) return [tile, NOT_FOUND];
        return [tile, result.value.busy.includes(tile) ? BUSY : FAILED];
    });
}
