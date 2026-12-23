// External
import { Box3, Box3Helper, DoubleSide, Group, MeshStandardMaterial, Plane, Raycaster, Vector3 } from 'three';

// Ours
import type { PrecisionRegionView, PrecisionWindowView, ViewCamera, ViewportPx, WorkpieceSummary } from '@shared-types/generated';
import type { TileColumn } from '../format/tile_columns';
import { TileMesh } from './heightfield_mesh';
import { make_palette } from './tile_surface';
import type { MaterialPalette } from './tile_surface';
import { GEOMORPH_MS, NO_MORPH_T0, install_geomorph } from './tile_geomorph';
import type { GeomorphClock } from './tile_geomorph';
import { COARSEST_LEVEL, ViewState, decimation_step, level_of_raw } from './tile_decimation';
import { ColumnIndex } from './tile_seams';
import type { SurfaceSampler } from './tile_seams';
import { ColumnProjection, NO_TOP_LEVEL } from './column_projection';
import { TilePlaneBatch } from './tile_planes';
import { TileResidency } from './tile_residency_state';
import { ViewClip } from './view_clip';
import type { ResidencyHost } from './tile_residency_state';

import { DEFAULT_MATERIAL_COLOR, is_wood, material_color } from './stock_color';
export { DEFAULT_MATERIAL_COLOR, material_color } from './stock_color';

/** Resolution map colours, level 0 (finest) to 6 (coarsest): green to violet (plan 12 AR-21). */
export const LEVEL_COLORS: readonly number[] = [0x4caf50, 0x9ccc65, 0xd4e157, 0xffca28, 0xff8a65, 0xe57373, 0xba68c8];

/** The level of a column drawn at `pitch_mm` on a workpiece whose level-0 pitch is `full_pitch_mm` (0 to 6). */
export function level_of_column(pitch_mm: number, full_pitch_mm: number): number {
    if (!(pitch_mm > 0) || !(full_pitch_mm > 0)) return 0;
    return Math.min(LEVEL_COLORS.length - 1, Math.max(0, Math.round(Math.log2(pitch_mm / full_pitch_mm))));
}

/** What the view needs to apply: the changed columns (`null` removes one) and whether to drop all first. */
export interface ColumnUpdates {
    /** Drop every tile first. */
    is_cleared: boolean;
    /** Changed columns by `u/v` key. */
    columns: Map<string, TileColumn | null>;
}

/** The camera as the view needs it for client decimation, in the workpiece root's frame (part frame, mm). */
export interface PartCamera {
    /** Camera. */
    camera: ViewCamera;
    /** Viewport, px. */
    viewport_px: ViewportPx;
}

/** Resolution of the displayed surface under the pointer. */
export interface WorkpieceHover {
    level: number;
    pitch_mm: number;
    is_precision: boolean;
    position_mm: [number, number, number];
}

/** A replaced tile kept on screen until the tiles that replace it cover its area (plan 12 AR-22 step 2). */
interface Retired {
    tile: TileMesh;
    since_ms: number;
}

/** A running geomorph: its start and the replaced surfaces it starts from. */
interface Morph {
    t0_ms: number;
    source: ColumnIndex;
}

/** How long a replaced tile may wait for its replacement, ms. */
const RETIRED_MAX_MS = 1500;
/** Retired tiles sit this far below the live surface so the two never z-fight, mm. */
const RETIRED_DROP_MM = 0.01;
/** How often the decimation steps are re-evaluated, ms. */
const DECIMATION_PERIOD_MS = 100;
/** Most tiles rebuilt per frame for a decimation change (keeps frames short while zooming). */
const DECIMATION_BUDGET = 48;
/**
 * The workpiece in the 3D view: one mesh pair per tile column (`u/v` or `u/v@level`), updated in place, with
 * seams between levels, geomorph on level changes and client decimation (plan 12 AR-22). `root` lives in the
 * part frame, offset by the stock origin; add it to `MachineView.part_frame` so it moves with the table. No Vue
 * imports.
 */
export class WorkpieceView {
    /** Parent of every tile, in the machine frame (Z up). */
    public readonly root: Group = new Group();
    private readonly planes = new TilePlaneBatch(this.root);
    private readonly clock: GeomorphClock = { value: 0 };
    private readonly material: MeshStandardMaterial = install_geomorph(new MeshStandardMaterial({
        color: DEFAULT_MATERIAL_COLOR, roughness: 0.55, metalness: 0.35, side: DoubleSide,
    }), this.clock);
    private readonly index: ColumnIndex = new ColumnIndex();
    private readonly projection = new ColumnProjection();
    private readonly retired_index: ColumnIndex = new ColumnIndex();
    private readonly tiles: Map<string, TileMesh> = new Map();
    private readonly steps: Map<string, number> = new Map();
    private readonly retired: Map<string, Retired> = new Map();
    private readonly pending_steps: Map<string, number> = new Map();
    private readonly morphs: Map<string, Morph> = new Map();
    private is_reduced_motion = false;
    private readonly sampler: SurfaceSampler;
    private stock_bottom_mm = 0;
    private palette: MaterialPalette | null = null;
    private wood_top?: number;
    private stock_color = DEFAULT_MATERIAL_COLOR;
    private full_pitch_mm = 0;
    private target_pixels_per_cell = 1.5;
    private show_levels = false;
    private readonly precision_outlines: Box3Helper[] = [];
    private precision_regions: readonly PrecisionRegionView[] = [];
    private last_decimation_ms = Number.NEGATIVE_INFINITY;
    private last_camera = '';
    private readonly residency = new TileResidency();
    private readonly residency_host: ResidencyHost;
    private readonly level_materials: Map<number, MeshStandardMaterial> = new Map();
    /** Layer view: material above this part-frame height is hidden (`null`: everything shown). */
    public readonly clip = new ViewClip();

    /** Creates an empty view. */
    public constructor() {
        this.residency_host = {
            index: this.index,
            stock_bottom_mm: () => this.stock_bottom_mm,
            mesh_keys: () => this.tiles.keys(),
            rebuild: keys => this.rebuild(keys, new Set()),
            free_mesh: key => {
                const tile = this.tiles.get(key);
                if (tile === undefined) return;
                this.tiles.delete(key);
                this.morphs.delete(key);
                this.dispose_tile(tile);
            },
        };
        this.sampler = {
            height_at: (x, y) => this.index.height_at(x, y),
            level_at: (x, y) => {
                const entry = this.index.at(x, y);
                return entry === undefined ? undefined : entry.level + Math.log2(this.steps.get(entry.key) ?? 1);
            },
            lattice_origin: () => this.index.lattice_origin(),
        };
    }

    /** Number of tiles currently drawn (replaced tiles waiting for their replacement excluded). */
    public get tile_count(): number {
        return this.tiles.size;
    }

    /** Graphics memory use: estimated mesh bytes, tiles freed for the budget, frees so far, and whether the tiles in view alone exceed the budget. */
    public get residency_stats(): { gpu_bytes: number; evicted: number; evictions: number; is_over_budget: boolean } {
        const r = this.residency;
        return { gpu_bytes: r.total_bytes, evicted: r.evicted.size, evictions: r.evictions, is_over_budget: r.is_over_budget };
    }

    /** Applies a graphics preset: its decimation target and its tile mesh budget. */
    public apply_profile(profile: { target_pixels_per_cell: number; gpu_tile_budget_mb: number }): void {
        this.set_target_pixels_per_cell(profile.target_pixels_per_cell);
        this.set_gpu_budget_bytes(profile.gpu_tile_budget_mb * 1024 * 1024);
    }

    /** Sets the graphics budget for tile meshes (0: unlimited) and applies it at the next camera pass. */
    public set_gpu_budget_bytes(bytes: number): void {
        const value = Number.isFinite(bytes) && bytes > 0 ? Math.floor(bytes) : 0;
        if (value === this.residency.budget_bytes) return;
        this.residency.budget_bytes = value;
        this.last_camera = '';
    }

    /** Replaced tiles still drawn while their replacement loads. */
    public get retired_count(): number {
        return this.retired.size;
    }

    /** Tiles drawn with fewer samples than they hold (client decimation). */
    public get decimated_count(): number {
        let count = 0;
        for (const step of this.steps.values()) count += step > 1 ? 1 : 0;
        return count;
    }

    /** Sets the part-to-machine offset, the stock bottom (skirt depth) and the colour; rebuilds when the bottom moved. */
    public set_layout(summary: WorkpieceSummary | null, origin_mm: readonly [number, number, number]): void {
        this.root.position.set(origin_mm[0], origin_mm[1], origin_mm[2]);
        this.stock_color = material_color(summary?.materials_present ?? []);
        this.apply_stock_color();
        this.full_pitch_mm = summary?.full_pitch_mm ?? 0;
        const bottom = summary?.bounds_min_mm[2] ?? 0;
        const top = summary && is_wood(summary.materials_present[0] ?? '') ? summary.bounds_max_mm[2] : undefined;
        if (bottom !== this.stock_bottom_mm || top !== this.wood_top) {
            this.wood_top = top;
            if (this.palette) this.palette.wood_top = top;
            this.stock_bottom_mm = bottom;
            this.rebuild(new Set(this.tiles.keys()), new Set());
        }
    }

    /** Sets the server's material table: surfaces are then coloured by the material of each sample. */
    public set_material_table(entries: readonly { material_index: number; color_srgb: readonly number[] }[]): void {
        this.palette = entries.length === 0 ? null : make_palette(entries, DEFAULT_MATERIAL_COLOR);
        if (this.palette) this.palette.wood_top = this.wood_top;
        this.material.vertexColors = this.palette !== null;
        this.material.needsUpdate = true;
        this.apply_stock_color();
        this.rebuild(new Set(this.tiles.keys()), new Set());
    }

    /** The stock material's own colour: white under vertex colours (they multiply it). */
    private apply_stock_color(): void {
        this.material.color.setHex(this.palette === null ? this.stock_color : 0xffffff);
    }

    /** Sets the quality the client decimation targets (the policy's `target_pixels_per_cell`). */
    public set_target_pixels_per_cell(value: number): void {
        if (value > 0 && value !== this.target_pixels_per_cell) {
            this.target_pixels_per_cell = value;
            this.last_camera = '';
        }
    }

    /** Disables animated level transitions while keeping seam coverage and tile updates. */
    public set_reduced_motion(enabled: boolean): void {
        if (this.is_reduced_motion === enabled) return;
        this.is_reduced_motion = enabled;
        const transitioning = new Set(this.morphs.keys());
        this.morphs.clear();
        if (transitioning.size > 0) this.rebuild(transitioning, new Set());
    }

    /**
     * Applies column changes. A removed column's mesh is retired (kept, slightly lowered) until new columns cover its
     * area; a column at a new key morphs from the retired surface it replaces. Every tile whose border meets a
     * changed tile is rebuilt so seams follow.
     */
    public apply(updates: ColumnUpdates): void {
        if (updates.is_cleared) this.clear();
        const dirty = new Set<string>();
        const fresh = new Set<string>();
        for (const [key, column] of this.projection.apply(updates.columns, this.full_pitch_mm)) {
            const old = this.index.get(key);
            if (column === null) {
                if (old !== undefined) {
                    this.touch(old, dirty);
                    this.index.delete(key);
                    this.residency.forget(key);
                    this.retire(key, old);
                }
                continue;
            }
            if (!this.tiles.has(key)) fresh.add(key);
            this.index.set(key, column);
            // The column itself always rebuilds, even when its key's level and its pitch disagree (the lookup
            // by position uses the key's level lattice).
            dirty.add(key);
            this.touch(column, dirty);
        }
        this.rebuild(dirty, fresh);
        this.drop_covered();
    }

    /** Adds the keys of every column whose area meets `column`'s area grown by one sample to `dirty`. */
    private touch(column: TileColumn, dirty: Set<string>): void {
        const p = column.pitch_mm;
        const x1 = column.origin_x_mm + column.width * p;
        const y1 = column.origin_y_mm + column.height * p;
        for (const key of this.index.keys_touching(column.origin_x_mm - p, column.origin_y_mm - p, x1 + p, y1 + p)) {
            dirty.add(key);
        }
    }

    /** Keeps a removed column's mesh until its area is covered again. */
    private retire(key: string, column: TileColumn): void {
        const tile = this.tiles.get(key);
        for (const map of [this.tiles, this.steps, this.pending_steps, this.morphs]) map.delete(key);
        this.residency.dropped(key);
        if (tile === undefined) return;
        const previous = this.retired.get(key);
        if (previous !== undefined) this.dispose_tile(previous.tile);
        tile.group.position.z = -RETIRED_DROP_MM;
        tile.release_plane();
        tile.group.updateMatrix();
        this.retired.set(key, { tile, since_ms: this.clock.value });
        this.retired_index.set(key, column);
    }

    /** Disposes retired tiles whose whole area the live columns cover, or that waited too long. */
    private drop_covered(): void {
        for (const [key, entry] of this.retired) {
            const column = this.retired_index.get(key);
            const expired = this.clock.value - entry.since_ms > RETIRED_MAX_MS;
            if (column === undefined || expired || this.covered(column)) {
                this.dispose_tile(entry.tile);
                this.retired.delete(key);
                this.retired_index.delete(key);
            }
        }
    }

    /** Whether live columns hold every sample place of `column` (checked on a 5 x 5 grid of points). */
    private covered(column: TileColumn): boolean {
        const w = column.width * column.pitch_mm;
        const h = column.height * column.pitch_mm;
        for (let j = 0; j < 5; j += 1) {
            for (let i = 0; i < 5; i += 1) {
                const x = column.origin_x_mm + (i + 0.5) / 5 * w;
                const y = column.origin_y_mm + (j + 0.5) / 5 * h;
                if (this.index.at(x, y) === undefined) return false;
            }
        }
        return true;
    }

    /**
     * Per-frame work: advances the geomorph clock, drops retired tiles that waited too long and, at most every
     * `DECIMATION_PERIOD_MS` and only when the camera moved, re-evaluates which tiles to draw decimated; rebuilds
     * at most `DECIMATION_BUDGET` tile changes per frame, including completed geomorphs.
     */
    public frame(now_ms: number, camera: () => PartCamera | null): boolean {
        this.clock.value = now_ms;
        this.update_clip_plane();
        const retired = this.retired.size;
        if (retired > 0) this.drop_covered();
        let residency_changed = false;
        if (now_ms - this.last_decimation_ms >= DECIMATION_PERIOD_MS) {
            this.last_decimation_ms = now_ms;
            const view = camera();
            const signature = view === null ? '' : JSON.stringify(view);
            const camera_moved = view !== null && signature !== this.last_camera;
            if (view !== null && camera_moved) {
                this.last_camera = signature;
                this.plan_decimation(view);
            }
            if (view !== null && (camera_moved || this.residency.is_dirty)) {
                this.residency.is_dirty = false;
                residency_changed = this.residency.manage(view, now_ms, this.residency_host);
            }
        }
        if (this.pending_steps.size > 0 || this.morphs.size > 0) {
            const batch = new Set<string>();
            for (const [key, morph] of this.morphs) {
                if (batch.size >= DECIMATION_BUDGET) break;
                if (now_ms - morph.t0_ms < GEOMORPH_MS) continue;
                this.morphs.delete(key);
                batch.add(key);
            }
            for (const [key, step] of this.pending_steps) {
                if (batch.size >= DECIMATION_BUDGET) break;
                this.pending_steps.delete(key);
                if (this.index.get(key) === undefined || this.steps.get(key) === step) continue;
                this.steps.set(key, step);
                const column = this.index.get(key);
                if (column !== undefined) this.touch(column, batch);
            }
            if (batch.size > 0) {
                this.rebuild(batch, new Set());
                return true;
            }
        }
        return residency_changed || this.morphs.size > 0 || this.retired.size !== retired;
    }

    /** Queues the decimation step every tile wants for `view` (plan 12 AR-22 step 4). */
    private plan_decimation(view: PartCamera): void {
        const state = ViewState.create(view.camera, view.viewport_px);
        if (state === null || !(this.full_pitch_mm > 0)) return;
        for (const entry of this.index.values()) {
            const c = entry.column;
            const box = {
                min: [c.origin_x_mm, c.origin_y_mm, this.stock_bottom_mm] as const,
                max: [c.origin_x_mm + c.width * c.pitch_mm, c.origin_y_mm + c.height * c.pitch_mm,
                    this.index.top_of(c, this.stock_bottom_mm)] as const,
            };
            const raw = state.raw_level(box, this.full_pitch_mm, this.target_pixels_per_cell);
            const wanted = raw === null ? null : level_of_raw(raw, COARSEST_LEVEL, Math.min(0, entry.level));
            const step = decimation_step(entry.level, wanted, Math.min(c.width, c.height));
            if ((this.steps.get(entry.key) ?? 1) !== step) {
                this.pending_steps.set(entry.key, step);
            } else {
                this.pending_steps.delete(entry.key);
            }
        }
    }

    /**
     * Layer view: hides the material above `height_mm` (part frame Z, from the stock's minimum corner) so a print
     * can be inspected layer by layer; `null` shows everything. The cut follows the workpiece when the bed moves.
     */
    public set_clip_height(height_mm: number | null): void {
        this.clip.set_height(height_mm);
        this.apply_clip();
        for (const tile of this.tiles.values()) tile.set_cap(this.clip.height_mm);
    }

    /** Section gauge (`ViewClip.set_section`, local frame); the inspection overlay draws its exact cap. */
    public set_section(section: { axis: 0 | 1 | 2; local_mm: number; keep_positive: boolean } | null): void {
        this.clip.set_section(section);
        this.apply_clip();
        for (const tile of this.tiles.values()) tile.set_cap(null);
    }

    private apply_clip(): void {
        const planes = this.clip.planes();
        for (const material of [this.material, ...this.level_materials.values()]) {
            const count = material.clippingPlanes?.length ?? 0;
            material.clippingPlanes = planes;
            if (count !== planes.length) material.needsUpdate = true; // the plane itself moves in place
        }
        this.update_clip_plane();
    }

    /** Current layer view height, part frame mm (`null`: off). */
    public get clip_height(): number | null {
        return this.clip.height_mm;
    }

    /** The world-space clipping plane while a cut is on (as of the last frame or change). */
    public get clip_plane_world(): Plane | null {
        return this.clip.is_on ? this.clip.world : null;
    }

    /** Moves the world-space clipping plane to the cut in the workpiece's current pose. */
    private update_clip_plane(): void {
        if (!this.clip.is_on) return;
        this.root.updateWorldMatrix(true, false);
        this.clip.update(this.root.matrixWorld);
    }

    /** Shows or hides the resolution map: tiles tinted by their level instead of the stock colour. */
    public set_level_map(on: boolean): void {
        this.show_levels = on;
        this.update_precision_outline();
        for (const [key, tile] of this.tiles) {
            const column = this.index.get(key);
            if (column !== undefined) tile.set_material(this.material_for(column));
        }
    }

    /** Draws the committed probe window in the workpiece frame when the resolution map is visible. */
    public set_precision_window(window: PrecisionWindowView | null): void {
        const regions = window?.regions ?? [];
        this.precision_regions = regions.length > 0 ? regions : window === null ? [] : [window];
        while (this.precision_outlines.length > this.precision_regions.length) {
            const outline = this.precision_outlines.pop();
            outline?.removeFromParent();
            outline?.dispose();
        }
        this.precision_regions.forEach((region, index) => {
            const outline = this.precision_outlines[index] ?? new Box3Helper(new Box3(), 0x41c8ed);
            this.precision_outlines[index] = outline;
            outline.box.min.fromArray(region.bounds_min_mm);
            outline.box.max.fromArray(region.bounds_max_mm);
        });
        this.update_precision_outline();
    }

    private update_precision_outline(): void {
        for (const outline of this.precision_outlines) {
            if (this.show_levels) {
                if (outline.parent === null) this.root.add(outline);
            } else {
                outline.removeFromParent();
            }
        }
    }

    /** Reads the currently drawn tile and precision coverage at the closest visible stock hit. */
    public hover(raycast: Raycaster): WorkpieceHover | null {
        this.root.updateWorldMatrix(true, true);
        const groups = [...this.tiles.values()].map(tile => tile.group);
        for (const hit of raycast.intersectObjects(groups, true)) {
            const sample = this.sample_at(hit.point);
            if (sample) return sample;
        }
        return null;
    }
    /** Reuse a known surface hit from the workshop's raycast. */
    public sample_at(world: Vector3): WorkpieceHover | null {
        const point = this.root.worldToLocal(world.clone());
        if (this.clip.hides(point)) return null;
        const entry = this.index.at(point.x, point.y);
        if (entry === undefined) return null;
        const column = entry.column;
        const i = Math.floor((point.x - column.origin_x_mm) / column.pitch_mm);
        const j = Math.floor((point.y - column.origin_y_mm) / column.pitch_mm);
        const sampled_level = column.top_levels?.[j * column.width + i];
        const level = sampled_level === undefined || sampled_level === NO_TOP_LEVEL
            ? (column.source_level ?? entry.level) : sampled_level;
        return {
            level,
            pitch_mm: column.pitch_mm * 2 ** (level - entry.level),
            position_mm: [point.x, point.y, point.z],
            is_precision: this.precision_regions.some(region => [point.x, point.y, point.z].every(
                (coordinate, axis) => coordinate >= (region.bounds_min_mm[axis] ?? Infinity)
                    && coordinate <= (region.bounds_max_mm[axis] ?? -Infinity),
            )),
        };
    }

    /** The material of a tile: the stock's, or its level colour while the map is shown. */
    private material_for(column: TileColumn): MeshStandardMaterial {
        if (!this.show_levels) return this.material;
        const level = column.source_level ?? (column.pitch_mm < this.full_pitch_mm
            ? -1 : level_of_column(column.pitch_mm, this.full_pitch_mm));
        let material = this.level_materials.get(level);
        if (material === undefined) {
            material = install_geomorph(new MeshStandardMaterial({
                color: level < 0 ? 0x41c8ed : LEVEL_COLORS[level], roughness: 0.8, metalness: 0, side: DoubleSide,
                clippingPlanes: this.clip.planes(),
            }), this.clock);
            this.level_materials.set(level, material);
        }
        return material;
    }

    /** Rebuilds the listed tiles that have data; tiles in `fresh` morph from the retired surface under them. */
    private rebuild(keys: ReadonlySet<string>, fresh: ReadonlySet<string>): void {
        for (const key of keys) {
            const entry = this.index.entry(key);
            if (entry === undefined) continue;
            const column = entry.column;
            if (this.residency.evicted.has(key)) {
                this.residency.is_dirty = true;
                continue;
            }
            let tile = this.tiles.get(key);
            if (tile === undefined) {
                tile = new TileMesh(this.material, this.planes);
                this.tiles.set(key, tile);
                this.root.add(tile.group);
            }
            const morph = this.morph_of(key, column, fresh.has(key));
            tile.update(column, this.sampler, this.stock_bottom_mm, {
                level: entry.level,
                step: this.steps.get(key) ?? 1,
                old_surface: morph === null ? null : (x, y) => morph.source.height_at(x, y),
                morph_t0: morph === null ? NO_MORPH_T0 : morph.t0_ms,
                palette: this.palette,
            });
            tile.set_cap(this.clip.height_mm);
            tile.set_material(this.material_for(column));
            this.residency.built(key, tile.bytes, this.clock.value);
        }
    }

    /**
     * The geomorph a tile is drawn with: a new tile over retired surfaces starts one (from a copy of those surfaces,
     * so it survives their disposal); a running one continues through rebuilds until `GEOMORPH_MS` passed.
     */
    private morph_of(key: string, column: TileColumn, is_fresh: boolean): Morph | null {
        if (this.is_reduced_motion) return null;
        const running = this.morphs.get(key);
        if (running !== undefined) {
            if (this.clock.value - running.t0_ms < GEOMORPH_MS) return running;
            this.morphs.delete(key);
        }
        if (!is_fresh || this.retired_index.size === 0) return null;
        const p = column.pitch_mm;
        const under = this.retired_index.keys_touching(
            column.origin_x_mm + p / 2, column.origin_y_mm + p / 2,
            column.origin_x_mm + (column.width - 0.5) * p, column.origin_y_mm + (column.height - 0.5) * p,
        );
        if (under.length === 0) return null;
        const source = new ColumnIndex();
        for (const old of under) {
            const retired = this.retired_index.get(old);
            if (retired !== undefined) source.set(old, retired);
        }
        const morph = { t0_ms: this.clock.value, source };
        this.morphs.set(key, morph);
        return morph;
    }

    /** Removes a tile's meshes from the scene and frees them. */
    private dispose_tile(tile: TileMesh): void {
        this.root.remove(tile.group);
        tile.dispose();
    }

    /** Drops every tile (live and retired) and frees its geometry (reset or delete). */
    public clear(): void {
        for (const tile of this.tiles.values()) this.dispose_tile(tile);
        for (const entry of this.retired.values()) this.dispose_tile(entry.tile);
        this.tiles.clear();
        this.residency.clear();
        for (const map of [this.steps, this.pending_steps, this.morphs, this.retired]) map.clear();
        this.retired_index.clear();
        this.index.clear();
        this.projection.clear();
    }

    /** Frees every geometry and the material. */
    public dispose(): void {
        this.clear();
        this.planes.dispose();
        this.material.dispose();
        this.set_precision_window(null);
        for (const material of this.level_materials.values()) material.dispose();
        this.level_materials.clear();
        this.root.removeFromParent();
    }
}
