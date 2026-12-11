/**
 * Graphics memory budget for tile meshes (plan 07 S7.9 to S7.12, item 8): which tile meshes to free so the drawn
 * tiles fit `budget_bytes`. Pure bookkeeping, no three.js: the view frees and rebuilds the meshes it is told to.
 *
 * Resolution-aware order: a tile in view is never freed; among tiles out of view the one seen longest ago goes
 * first, and when several were last seen at the same moment the finest level (most samples, so most bytes and
 * the cheapest to rebuild from the data the store still holds) goes first, so coarse overview tiles stay.
 */

/** One tile mesh the budget accounts for. */
export interface ResidentTile {
    /** Column key (`u/v` or `u/v@level`). */
    key: string;
    /** Estimated graphics bytes of the mesh. */
    bytes: number;
    /** Tile level: 0 is the finest, larger is coarser (a negative level is a precision window tile). */
    level: number;
    /** Last frame time at which the tile was in view, ms. */
    last_seen_ms: number;
    /** Whether the tile is in view now. */
    is_visible: boolean;
}

/** The outcome of one budget pass. */
export interface ResidencyPlan {
    /** Keys whose meshes to free, in the order they were chosen. */
    evict: string[];
    /** Bytes kept after the evictions. */
    kept_bytes: number;
    /** True when the tiles in view alone exceed the budget (nothing more can be freed without hiding them). */
    is_over_budget: boolean;
}

/** Chooses the meshes to free so the rest fits `budget_bytes`; a non-positive budget means unlimited. */
export function plan_residency(tiles: readonly ResidentTile[], budget_bytes: number): ResidencyPlan {
    let total = 0;
    for (const tile of tiles) total += tile.bytes;
    if (!(budget_bytes > 0) || total <= budget_bytes) {
        return { evict: [], kept_bytes: total, is_over_budget: false };
    }
    const candidates = tiles.filter(tile => !tile.is_visible).sort((a, b) => a.last_seen_ms - b.last_seen_ms
        || a.level - b.level || b.bytes - a.bytes || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
    const evict: string[] = [];
    for (const tile of candidates) {
        if (total <= budget_bytes) break;
        evict.push(tile.key);
        total -= tile.bytes;
    }
    return { evict, kept_bytes: total, is_over_budget: total > budget_bytes };
}
