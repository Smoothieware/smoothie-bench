// External
import { InstancedMesh, Mesh, MeshBasicMaterial, MeshStandardMaterial, Raycaster, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import type { ViewCamera, ViewportPx } from '@shared-types/generated';
import type { TileColumn } from '../format/tile_columns';
import { TileMesh } from '../three/heightfield_mesh';
import { COARSEST_LEVEL, ViewState, decimation_step, level_of_raw } from '../three/tile_decimation';
import { GEOMORPH_MS, NO_MORPH_T0, geomorph_blend, geomorph_height, install_geomorph } from '../three/tile_geomorph';
import { tile_plane } from '../three/tile_planes';
import { ColumnIndex, NO_NEIGHBORS, stitch_borders } from '../three/tile_seams';
import { WorkpieceView } from '../three/WorkpieceView';
import { make_summary } from './fixtures';
import table from './data/screen_level_table.json';

/** One row of the table the Rust test `emit_level_table` wrote. */
interface Row {
    camera: ViewCamera;
    viewport_px: ViewportPx;
    min: [number, number, number];
    max: [number, number, number];
    full_pitch_mm: number;
    target_pixels_per_cell: number;
    raw: number | null;
    level: number | null;
}

/** SYNTHETIC square column: `size` samples at `pitch_mm` from tile `(u, v)` of its level, heights from `height(i, j)`. */
function column(u: number, v: number, size: number, pitch_mm: number, height: (i: number, j: number) => number): TileColumn {
    const top = new Float32Array(size * size);
    for (let j = 0; j < size; j += 1) {
        for (let i = 0; i < size; i += 1) {
            top[j * size + i] = height(i, j);
        }
    }
    return {
        u, v, width: size, height: size, pitch_mm, origin_x_mm: u * size * pitch_mm, origin_y_mm: v * size * pitch_mm,
        top, bottom: new Float32Array(size * size).fill(0), version: 1,
    };
}

describe('instanced planar stock tops', () => {
    it('recognises flat rectangular coverage and keeps holes and mixed materials on the grid', () => {
        const source = column(0, 0, 2, 1, () => 3);
        const heights = Float32Array.of(3, 3, NaN, 3, 3, NaN, NaN, NaN, NaN);
        expect(tile_plane(source, heights, 1)).toMatchObject({ x_mm: 0.5, y_mm: 0.5, z_mm: 3, width_mm: 1, height_mm: 1 });
        expect(tile_plane({ ...source, material: Uint8Array.of(0, 1, 0, 0) }, heights, 1)).toBeNull();
        heights[4] = NaN;
        expect(tile_plane(source, heights, 1)).toBeNull();
    });

    it('uses one draw for many planar tops and restores the edited grid without changing picking', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        const columns = new Map(Array.from({ length: 10 }, (_, index) => {
            const u = index * 2;
            return [`${u}/0`, column(u, 0, 4, 1, () => 3)] as const;
        }));
        view.apply({ is_cleared: false, columns });
        const batch = view.root.children.find(child => child instanceof InstancedMesh);
        expect(batch?.count).toBe(10);
        const first_top = view.root.children[0]?.children[0];
        expect(first_top?.visible).toBe(false);
        const last_top = view.root.children.filter(child => !(child instanceof InstancedMesh)).at(-1)?.children[0];
        expect(last_top instanceof Mesh && last_top.geometry.drawRange.count).toBe(6);
        const ray = new Raycaster(new Vector3(0.5, 0.5, 10), new Vector3(0, 0, -1));
        expect(view.hover(ray)?.position_mm[2]).toBe(3);

        view.apply({ is_cleared: false, columns: new Map([['0/0', column(0, 0, 4, 1, i => 3 - i)]]) });
        expect(batch?.count).toBe(9);
        expect(first_top?.visible).toBe(true);
        expect(view.hover(ray)?.position_mm[2]).toBeCloseTo(2.5);
        view.dispose();
        expect(batch?.parent).toBeNull();
    });
});

describe('client decimation (plan 12 AR-22)', () => {
    it('should compute the same screen-space level as the server for every row of the Rust table', () => {
        const rows = table as unknown as Row[];
        expect(rows).toHaveLength(50);
        for (const [n, row] of rows.entries()) {
            const state = ViewState.create(row.camera, row.viewport_px);
            const raw = state === null ? null : state.raw_level({ min: row.min, max: row.max }, row.full_pitch_mm, row.target_pixels_per_cell);
            if (row.raw === null) {
                expect(raw, `row ${n}`).toBeNull();
                continue;
            }
            expect(raw, `row ${n}`).not.toBeNull();
            expect(Math.abs((raw ?? 0) - row.raw), `row ${n}`).toBeLessThan(1e-9);
            expect(level_of_raw(raw ?? 0, COARSEST_LEVEL), `row ${n}`).toBe(row.level);
        }
    });

    it('should decimate a tile only when it is finer than the screen needs, keeping at least one cell', () => {
        expect(decimation_step(0, null, 32)).toBe(1);
        expect(decimation_step(2, 2, 32)).toBe(1);
        expect(decimation_step(2, 1, 32)).toBe(1);
        expect(decimation_step(0, 1, 32)).toBe(2);
        expect(decimation_step(0, 3, 32)).toBe(8);
        expect(decimation_step(0, 6, 32)).toBe(16);
        expect(decimation_step(4, 6, 16)).toBe(4);
        expect(decimation_step(0, 6, 4)).toBe(2);
        expect(level_of_raw(Number.NaN, 6)).toBe(6);
        expect(level_of_raw(-3.2, 6)).toBe(0);
        expect(level_of_raw(2.7, 6)).toBe(2);
    });

    it('should draw a far tile with fewer samples and restore it when the camera comes close', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 0.1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map([['0/0', column(0, 0, 32, 0.1, () => 2)]]) });
        const top = (view.root.children[0]!.children[0] as Mesh).geometry;
        const full = top.drawRange.count;
        expect(full / 6).toBe(31 * 31);
        const camera = (z: number): ViewCamera => ({ kind: 'perspective', position: [1.6, 1.6, z], target: [1.6, 1.6, 0], up: [0, 1, 0], fov_y_deg: 45 });
        view.frame(1000, () => ({ camera: camera(5000), viewport_px: { width: 1600, height: 900 } }));
        expect(view.decimated_count).toBe(1);
        expect(top.drawRange.count).toBeLessThan(full / 16);
        view.frame(2000, () => ({ camera: camera(20), viewport_px: { width: 1600, height: 900 } }));
        expect(view.decimated_count).toBe(0);
        expect(top.drawRange.count).toBe(full);
        view.dispose();
    });
});

describe('seams between levels (plan 12 AR-22)', () => {
    // SYNTHETIC: a coarse level-1 tile (4 samples at 2 mm) left of a fine level-0 tile (4 samples at 1 mm).
    const coarse = column(0, 0, 4, 2, (_i, j) => j * j);
    const fine = column(2, 0, 4, 1, (i, j) => (i === 0 ? [0, 7, 2, 9][j] ?? 0 : 50));

    it('should find columns across levels and interpolate a coarser column between its samples', () => {
        const index = new ColumnIndex();
        index.set('0/0@1', coarse);
        index.set('2/0', fine);
        expect(index.at(1, 1)?.key).toBe('0/0@1');
        expect(index.at(8, 1)?.key).toBe('2/0');
        expect(index.at(12, 1)).toBeUndefined();
        expect(index.height_at(0, 2)).toBe(1);
        expect(index.height_at(0, 3)).toBe(2.5);
        expect(index.keys_touching(7, 0, 9, 1).sort()).toEqual(['0/0@1', '2/0']);
        expect(index.lattice_origin()).toEqual([0, 0]);
    });

    it('should replace the finer border vertices between coarse samples by linear interpolation', () => {
        const index = new ColumnIndex();
        index.set('0/0@1', coarse);
        index.set('2/0', fine);
        const heights = new Float32Array(25).fill(50);
        for (let j = 0; j < 4; j += 1) {
            heights[j * 5] = fine.top[j * 4] ?? 0;
        }
        heights[20] = Number.NaN;
        const changed = stitch_borders(heights, 4, 4, 8, 0, 1, 0, index);
        expect(changed).toBe(1);
        // the vertex at y = 1 lies between the coarse samples at y = 0 and y = 2: (0 + 2) / 2
        expect(heights[5]).toBe(1);
        // y = 3 would need the missing vertex at y = 4: kept
        expect(heights[15]).toBe(9);
        // a neighbour at the same or a finer level changes nothing
        expect(stitch_borders(new Float32Array(25).fill(1), 4, 4, 0, 0, 2, 1, index)).toBe(0);
    });

    it('should close the gap a tile left beside a neighbour of another level', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map([
            ['0/0@1', column(0, 0, 4, 2, () => 3)], ['2/0', column(2, 0, 4, 1, () => 3)], ['2/1', column(2, 1, 4, 1, () => 3)],
        ]) });
        // the coarse tile borrows its far column from the finer tiles: 4 x 3 cells instead of 3 x 3 (its top row
        // has nothing above it)
        const coarse_top = (view.root.children[0]!.children[0] as Mesh).geometry;
        expect(coarse_top.drawRange.count / 6).toBe(12);
        expect(coarse_top.getAttribute('position').array[3 * 4 + 2]).toBe(3);
        view.dispose();
    });
});

describe('geomorph (plan 12 AR-22)', () => {
    it('should blend from the old surface to the new over the geomorph time with a smoothstep', () => {
        expect(GEOMORPH_MS).toBe(200);
        expect(geomorph_blend(0, 0)).toBe(0);
        expect(geomorph_blend(100, 0)).toBe(0.5);
        expect(geomorph_blend(200, 0)).toBe(1);
        expect(geomorph_blend(-50, 0)).toBe(0);
        expect(geomorph_blend(1e6, 0)).toBe(1);
        expect(geomorph_blend(50, 0)).toBeCloseTo(0.15625, 10);
        expect(geomorph_height(2, 4, 0.25)).toBe(2.5);
        expect(geomorph_blend(0, NO_MORPH_T0)).toBe(1);
    });

    it('should patch the vertex shader to mix the old and new heights', () => {
        const material = install_geomorph(new MeshStandardMaterial(), { value: 5 });
        const shader = { uniforms: {} as Record<string, { value: number }>, vertexShader: 'void main() {\n#include <begin_vertex>\n}' };
        (material.onBeforeCompile as unknown as (s: typeof shader) => void)(shader);
        expect(material.customProgramCacheKey()).toBe('geomorph');
        expect(shader.vertexShader).toContain('attribute float old_z;');
        expect(shader.vertexShader).toContain('mix(old_z, transformed.z');
        expect(shader.uniforms['u_geomorph_now']?.value).toBe(5);
        expect(shader.uniforms['u_geomorph_ms']?.value).toBe(200);
    });

    it('should keep a replaced tile until its replacements cover it and morph them from its surface', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 1, bounds_min_mm: [0, 0, -5] }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map([['0/0@1', column(0, 0, 2, 2, () => 4)]]) });
        view.frame(500, () => null);
        view.apply({ is_cleared: false, columns: new Map<string, TileColumn | null>([['0/0@1', null], ['0/0', column(0, 0, 2, 1, () => 1)]]) });
        expect(view.tile_count).toBe(1);
        expect(view.retired_count).toBe(1);
        const morphing = view.root.children.find(group => group.position.z === 0)!;
        const geometry = (morphing.children[0] as Mesh).geometry;
        expect(Array.from(geometry.getAttribute('old_z').array.slice(0, 4))).toEqual([4, 4, 4, 4]);
        expect(geometry.getAttribute('morph_t0').array[0]).toBe(500);
        view.apply({ is_cleared: false, columns: new Map([['1/0', column(1, 0, 2, 1, () => 1)], ['0/1', column(0, 1, 2, 1, () => 1)]]) });
        expect(view.retired_count).toBe(1);
        view.apply({ is_cleared: false, columns: new Map([['1/1', column(1, 1, 2, 1, () => 1)]]) });
        expect(view.retired_count).toBe(0);
        // rebuilt as a neighbour while blending: the morph goes on from the replaced surface
        expect(geometry.getAttribute('morph_t0').array[0]).toBe(500);
        expect(geometry.getAttribute('old_z').array[0]).toBe(4);
        // The frame after the blend retires its capture, even if the simulator sends no further edits.
        view.frame(500 + GEOMORPH_MS, () => null);
        expect(geometry.getAttribute('morph_t0').array[0]).toBe(NO_MORPH_T0);
        view.apply({ is_cleared: false, columns: new Map([['1/1', column(1, 1, 2, 1, () => 0.5)]]) });
        const all = view.root.children.map(group => (group.children[0] as Mesh).geometry.getAttribute('morph_t0').array[0]);
        expect(all).toEqual([NO_MORPH_T0, NO_MORPH_T0, NO_MORPH_T0, NO_MORPH_T0]);
        view.dispose();
    });

    it('should draw a lone tile without neighbours as before', () => {
        const mesh = new TileMesh(new MeshBasicMaterial());
        mesh.update(column(0, 0, 2, 1, () => 3), NO_NEIGHBORS, -5);
        expect(mesh.top.drawRange.count / 3).toBe(2);
        mesh.dispose();
    });
});
