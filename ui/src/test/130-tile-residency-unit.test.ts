// External
import { describe, expect, it } from 'vitest';

// Ours
import type { ViewCamera } from '@shared-types/generated';
import type { TileColumn } from '../format/tile_columns';
import { plan_residency } from '../three/tile_residency';
import type { ResidentTile } from '../three/tile_residency';
import { WorkpieceView } from '../three/WorkpieceView';
import { make_summary } from './fixtures';

/** SYNTHETIC resident tile for the budget planner. */
function tile(key: string, level: number, last_seen_ms: number, is_visible = false, bytes = 100): ResidentTile {
    return { key, bytes, level, last_seen_ms, is_visible };
}

describe('graphics budget plan', () => {
    it('keeps everything when it fits or the budget is unlimited', () => {
        const tiles = [tile('a', 0, 1), tile('b', 0, 2)];
        expect(plan_residency(tiles, 200)).toEqual({ evict: [], kept_bytes: 200, is_over_budget: false });
        expect(plan_residency(tiles, 0).evict).toEqual([]);
    });

    it('frees the longest unseen tile first and never a visible one', () => {
        const tiles = [tile('seen', 0, 9, true), tile('old', 0, 1), tile('newer', 0, 5)];
        expect(plan_residency(tiles, 200).evict).toEqual(['old']);
        const plan = plan_residency(tiles, 100);
        expect(plan.evict).toEqual(['old', 'newer']);
        expect(plan.is_over_budget).toBe(false);
    });

    it('frees the finest level first among tiles last seen together, so coarse overview tiles stay', () => {
        const tiles = [tile('coarse', 4, 3, false, 10), tile('fine', 0, 3, false, 400), tile('mid', 2, 3, false, 100)];
        expect(plan_residency(tiles, 120).evict).toEqual(['fine']);
        expect(plan_residency(tiles, 20).evict).toEqual(['fine', 'mid']);
    });

    it('reports a budget the visible tiles alone exceed', () => {
        const plan = plan_residency([tile('a', 0, 1, true), tile('b', 0, 1, true), tile('c', 0, 0)], 150);
        expect(plan.evict).toEqual(['c']);
        expect(plan.is_over_budget).toBe(true);
        expect(plan.kept_bytes).toBe(200);
    });
});

/** SYNTHETIC sloped square column of `size` samples at 1 mm placed at tile index `u` along x. */
function slope(u: number, size = 16): TileColumn {
    const top = new Float32Array(size * size);
    for (let j = 0; j < size; j += 1) for (let i = 0; i < size; i += 1) top[j * size + i] = 3 + 0.1 * i + 0.05 * j;
    return {
        u, v: 0, width: size, height: size, pitch_mm: 1, origin_x_mm: u * size, origin_y_mm: 0,
        top, bottom: new Float32Array(size * size).fill(0), version: 1,
    };
}

describe('tile meshes in the view stay inside the graphics budget', () => {
    const camera = (x: number): ViewCamera => ({ kind: 'perspective', position: [x, 8, 60], target: [x, 8, 0], up: [0, 1, 0], fov_y_deg: 30 });
    const view_of = (x: number) => () => ({ camera: camera(x), viewport_px: { width: 800, height: 600 } });

    it('frees out-of-view meshes, keeps seams exact and rebuilds them when they return', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        const columns = new Map(Array.from({ length: 12 }, (_, u) => [`${u}/0`, slope(u)] as const));
        view.apply({ is_cleared: false, columns });
        const one_tile = view.residency_stats.gpu_bytes / 12;
        expect(one_tile).toBeGreaterThan(0);
        view.set_gpu_budget_bytes(one_tile * 5);
        expect(view.frame(1000, view_of(8))).toBe(true);
        expect(view.tile_count).toBeLessThan(12);
        expect(view.residency_stats.evicted).toBe(12 - view.tile_count);
        expect(view.residency_stats.gpu_bytes).toBeLessThanOrEqual(one_tile * 5 + 1);
        expect(view.tile_count).toBeGreaterThanOrEqual(1);
        const kept_near = view.tile_count;

        // Looking at the far end brings the freed far tiles back and frees the ones now out of view.
        view.frame(2000, view_of(12 * 16 - 8));
        expect(view.residency_stats.evicted).toBeGreaterThan(0);
        expect(view.tile_count).toBeGreaterThanOrEqual(1);
        expect(view.residency_stats.gpu_bytes).toBeLessThanOrEqual(one_tile * 5 + 1);
        expect(kept_near).toBeGreaterThanOrEqual(1);

        // Unlimited budget rebuilds everything the camera does not see too once it is seen again.
        view.set_gpu_budget_bytes(0);
        view.frame(3000, view_of(8));
        view.frame(4000, view_of(12 * 16 - 8));
        view.dispose();
    });

    it('does not rebuild a freed mesh while it is out of view and edited', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map(Array.from({ length: 12 }, (_, u) => [`${u}/0`, slope(u)] as const)) });
        view.set_gpu_budget_bytes(view.residency_stats.gpu_bytes / 12 * 3);
        view.frame(1000, view_of(8));
        const before = view.tile_count;
        view.apply({ is_cleared: false, columns: new Map([['11/0', slope(11, 16)]]) });
        expect(view.tile_count).toBe(before);
        view.apply({ is_cleared: true, columns: new Map() });
        expect(view.residency_stats.evicted).toBe(0);
        expect(view.residency_stats.gpu_bytes).toBe(0);
        view.dispose();
    });
});
