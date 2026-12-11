// Ours
import { ViewState } from './tile_decimation';
import type { PartCamera } from './WorkpieceView';
import type { ColumnIndex } from './tile_seams';
import { plan_residency } from './tile_residency';
import type { ResidentTile } from './tile_residency';

/** What the residency pass needs from the view that owns the meshes. */
export interface ResidencyHost {
    readonly index: ColumnIndex;
    stock_bottom_mm(): number;
    /** Keys of the tiles that currently have a mesh. */
    mesh_keys(): Iterable<string>;
    /** Builds the meshes of tiles that came back into view. */
    rebuild(keys: Set<string>): void;
    /** Frees the mesh of one tile (its column stays in the index). */
    free_mesh(key: string): void;
}

/**
 * Graphics memory bookkeeping of the tile meshes (plan 07, tile GPU cache): which tiles were freed to stay in the
 * budget, how many bytes each mesh holds and when each was last in view.
 */
export class TileResidency {
    /** Budget in bytes (0: unlimited). */
    public budget_bytes = 0;
    public is_over_budget = false;
    public is_dirty = false;
    public evictions = 0;
    /** Tiles whose meshes were freed; their columns stay in the index and are rebuilt on return. */
    public readonly evicted: Set<string> = new Set();
    private readonly bytes: Map<string, number> = new Map();
    private readonly last_seen_ms: Map<string, number> = new Map();

    /** Estimated graphics bytes of the drawn meshes. */
    public get total_bytes(): number {
        let total = 0;
        for (const value of this.bytes.values()) total += value;
        return total;
    }

    /** Records a built mesh. */
    public built(key: string, bytes: number, now_ms: number): void {
        this.bytes.set(key, bytes);
        if (!this.last_seen_ms.has(key)) this.last_seen_ms.set(key, now_ms);
        this.is_dirty = true;
    }

    /** Forgets the mesh bytes of a tile that was replaced or removed. */
    public dropped(key: string): void {
        this.bytes.delete(key);
    }

    /** Forgets everything about a column that no longer exists. */
    public forget(key: string): void {
        this.evicted.delete(key);
        this.bytes.delete(key);
        this.last_seen_ms.delete(key);
    }

    /** Forgets everything. */
    public clear(): void {
        this.evicted.clear();
        this.bytes.clear();
        this.last_seen_ms.clear();
        this.is_over_budget = false;
    }

    /**
     * Rebuilds tiles that came back into view, then frees meshes out of view, longest unseen and finest first,
     * until the rest fits. Columns stay in the index (the store's arrays, no extra memory), so seams and picking
     * stay exact. Returns true when any mesh was built or freed.
     */
    public manage(view: PartCamera, now_ms: number, host: ResidencyHost): boolean {
        const state = ViewState.create(view.camera, view.viewport_px);
        if (state === null) return false;
        const visible = new Set<string>();
        for (const entry of host.index.values()) {
            const c = entry.column;
            const box = {
                min: [c.origin_x_mm, c.origin_y_mm, host.stock_bottom_mm()] as const,
                max: [c.origin_x_mm + c.width * c.pitch_mm, c.origin_y_mm + c.height * c.pitch_mm,
                    host.index.top_of(c, host.stock_bottom_mm())] as const,
            };
            if (state.sees(box)) {
                visible.add(entry.key);
                this.last_seen_ms.set(entry.key, now_ms);
            }
        }
        let changed = false;
        const returning = new Set<string>();
        for (const key of this.evicted) {
            if (visible.has(key)) returning.add(key);
        }
        if (returning.size > 0) {
            for (const key of returning) this.evicted.delete(key);
            host.rebuild(returning);
            changed = true;
        }
        const resident: ResidentTile[] = [];
        for (const key of host.mesh_keys()) {
            resident.push({
                key, bytes: this.bytes.get(key) ?? 0, level: host.index.entry(key)?.level ?? 0,
                last_seen_ms: this.last_seen_ms.get(key) ?? now_ms, is_visible: visible.has(key),
            });
        }
        const plan = plan_residency(resident, this.budget_bytes);
        this.is_over_budget = plan.is_over_budget;
        for (const key of plan.evict) {
            this.bytes.delete(key);
            host.free_mesh(key);
            this.evicted.add(key);
            this.evictions += 1;
            changed = true;
        }
        return changed;
    }
}
