/** Minimum gap between launch passes for different tiles. */
export const FETCH_INTERVAL_MS = 33;
/** Most heightfield requests in flight. */
export const MAX_IN_FLIGHT = 6;
/** Minimum gap between two requests for the same tile, in milliseconds. */
export const TILE_FETCH_MIN_INTERVAL_MS = 67;
/** Waiting tiles from which one batched read is used instead of single reads (a backlog, not live edits). */
export const BATCH_THRESHOLD = 8;
/** Most tiles in one batched read (the server accepts 256; plan 07 asks for 64). */
export const BATCH_MAX_TILES = 64;

/** Coalesces tile reads while limiting request concurrency and time spent refreshing one tile. */
export class TileRequestQueue {
    private readonly pending = new Set<string>();
    private readonly active = new Set<string>();
    private readonly cooldown = new Map<string, number>();
    private timer: ReturnType<typeof setTimeout> | null = null;
    /** Requests in flight: a batched read holds one slot for all its tiles. */
    private slots = 0;
    /** Tiles that were started inside a batched read, by the tile, so `complete` frees the slot once. */
    private readonly in_batch = new Set<string>();

    /** `request_batch` takes up to `BATCH_MAX_TILES` tiles; it returns false when it cannot start (tiles are dropped). */
    public constructor(
        private readonly request: (tile: string) => boolean,
        private readonly request_batch?: (tiles: string[]) => boolean,
        private readonly live = false,
    ) {}

    /** Number of requests in flight (a batched read counts once), including reads draining from an older generation. */
    public get in_flight(): number {
        return this.slots;
    }

    /** Number of queued and active reads. */
    public get size(): number {
        return this.pending.size + this.active.size;
    }

    /** Keeps one pending revision even when an older read is already in flight. */
    public enqueue(tile: string): void {
        this.pending.add(tile);
        this.schedule();
    }

    /** Releases a read without discarding changes that arrived while it was active. */
    public complete(tile: string): void {
        if (this.active.delete(tile) && !this.in_batch.delete(tile)) this.slots = Math.max(0, this.slots - 1);
        this.schedule();
    }

    /** Releases the tiles of one finished batched read and its single request slot. */
    public complete_batch(tiles: readonly string[]): void {
        for (const tile of tiles) {
            this.active.delete(tile);
            this.in_batch.delete(tile);
        }
        this.slots = Math.max(0, this.slots - 1);
        this.schedule();
    }

    /** Clears the pending generation while letting outstanding reads release their slots. */
    public clear_pending(): void {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
        this.pending.clear();
        this.cooldown.clear();
    }

    private schedule(): void {
        if (this.timer !== null || this.slots >= MAX_IN_FLIGHT || this.pending.size === 0) return;
        const now = performance.now();
        let next_ms = Infinity;
        for (const tile of this.pending) {
            if (this.active.has(tile)) continue;
            next_ms = Math.min(next_ms, this.cooldown.get(tile) ?? now);
            if (next_ms - now <= FETCH_INTERVAL_MS) break;
        }
        if (Number.isFinite(next_ms)) this.timer = setTimeout(() => this.pump(), Math.max(this.live ? 12 : FETCH_INTERVAL_MS, next_ms - now));
    }

    private pump(): void {
        this.timer = null;
        const now = performance.now();
        for (const [tile, until_ms] of this.cooldown) {
            if (now >= until_ms) this.cooldown.delete(tile);
        }
        while (this.request_batch !== undefined && this.slots < MAX_IN_FLIGHT) {
            const ready = [...this.pending].filter(tile => !this.active.has(tile) && !this.cooldown.has(tile));
            if (ready.length < (this.live ? 2 : BATCH_THRESHOLD)) break;
            this.launch_batch(ready.slice(0, BATCH_MAX_TILES), now);
        }
        for (const tile of this.pending) {
            if (this.slots >= MAX_IN_FLIGHT) break;
            if (this.active.has(tile) || this.cooldown.has(tile)) continue;
            this.pending.delete(tile);
            this.active.add(tile);
            this.slots += 1;
            if (this.request(tile)) this.cooldown.set(tile, now + TILE_FETCH_MIN_INTERVAL_MS);
            else {
                this.active.delete(tile);
                this.slots -= 1;
            }
        }
        this.schedule();
    }

    private launch_batch(tiles: string[], now: number): void {
        for (const tile of tiles) {
            this.pending.delete(tile);
            this.active.add(tile);
            this.in_batch.add(tile);
        }
        this.slots += 1;
        if (this.request_batch?.(tiles) === true) {
            for (const tile of tiles) this.cooldown.set(tile, now + TILE_FETCH_MIN_INTERVAL_MS);
        } else {
            this.complete_batch(tiles);
        }
    }
}
