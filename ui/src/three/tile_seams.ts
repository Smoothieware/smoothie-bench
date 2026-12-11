// Ours
import { parse_column_key } from '../format/tile_columns';
import type { TileColumn } from '../format/tile_columns';

/**
 * Seams between tiles of different levels (plan 12 AR-22 step 3). Each tile's grid is one sample larger than the
 * tile on its far sides; those extra samples are read from whichever column covers that place, at any level
 * (bilinear between a coarser column's samples). Where the neighbour across a border is coarser, the finer
 * tile's border heights between the coarse samples are replaced by linear interpolation of the samples that
 * coincide with the coarse lattice, so both tiles draw the same edge and no crack opens (nested lattices: coarse
 * samples are a subset of fine samples). A missing neighbour keeps the skirt down to the stock bottom.
 */

/** Lattice snapping tolerance, in samples. */
const EPS = 1e-6;

/** One indexed column with its key and level. */
export interface ColumnEntry {
    /** Column key `u/v` or `u/v@level`. */
    key: string;
    /** The merged surface. */
    column: TileColumn;
    /** Level (from the key). */
    level: number;
    /** Lattice coordinates from the key. */
    u: number;
    v: number;
}

/** The tile lattice of one level, learned from its columns: tile size and the place of tile (0, 0). */
interface LevelGrid {
    rows: Map<number, Map<number, ColumnEntry>>;
    span_x: number;
    span_y: number;
    x: number;
    y: number;
}

/** Columns by key with lookups by part-frame position across levels. */
export class ColumnIndex {
    private readonly entries: Map<string, ColumnEntry> = new Map();
    private readonly column_heights = new WeakMap<TileColumn, number>();
    private readonly grids: Map<number, LevelGrid> = new Map();
    private levels_sorted: number[] = [];

    /** Number of columns. */
    public get size(): number {
        return this.entries.size;
    }

    /**
     * Adds or replaces a column. A level's tile size is the largest column seen at that level (tiles at the far
     * stock edge may be narrower), and tile (0, 0) sits `u` tiles before the column.
     */
    public set(key: string, column: TileColumn): void {
        this.delete(key);
        const { level, u, v } = parse_column_key(key);
        const entry = { key, column, level, u, v };
        this.entries.set(key, entry);
        let grid = this.grids.get(level);
        if (grid === undefined) {
            grid = { rows: new Map(), span_x: 0, span_y: 0, x: Number.NaN, y: Number.NaN };
            this.grids.set(level, grid);
            this.levels_sorted = [...this.grids.keys()].sort((a, b) => a - b);
        }
        const row = grid.rows.get(v) ?? new Map<number, ColumnEntry>();
        row.set(u, entry);
        grid.rows.set(v, row);
        const span_x = column.width * column.pitch_mm;
        const span_y = column.height * column.pitch_mm;
        if (span_x > grid.span_x || Number.isNaN(grid.x)) {
            grid.span_x = Math.max(grid.span_x, span_x);
            grid.x = column.origin_x_mm - column.u * grid.span_x;
        }
        if (span_y > grid.span_y || Number.isNaN(grid.y)) {
            grid.span_y = Math.max(grid.span_y, span_y);
            grid.y = column.origin_y_mm - column.v * grid.span_y;
        }
    }

    /** Removes a column. */
    public delete(key: string): void {
        const old = this.entries.get(key);
        if (old === undefined) {
            return;
        }
        this.entries.delete(key);
        const grid = this.grids.get(old.level);
        if (grid !== undefined) {
            const row = grid.rows.get(old.v);
            row?.delete(old.u);
            if (row?.size === 0) grid.rows.delete(old.v);
            if (grid.rows.size === 0) {
                this.grids.delete(old.level);
                this.levels_sorted = [...this.grids.keys()].sort((a, b) => a - b);
            }
        }
    }

    /** Drops everything. */
    public clear(): void {
        this.entries.clear();
        this.grids.clear();
        this.levels_sorted = [];
    }

    /** The column of `key`. */
    public get(key: string): TileColumn | undefined {
        return this.entries.get(key)?.column;
    }

    /** The entry of `key`. */
    public entry(key: string): ColumnEntry | undefined {
        return this.entries.get(key);
    }

    /** Every entry. */
    public values(): IterableIterator<ColumnEntry> {
        return this.entries.values();
    }

    /** Highest top from this immutable column, or the stock bottom where it has no material. */
    public top_of(column: TileColumn, stock_bottom_mm: number): number {
        let high = this.column_heights.get(column);
        if (high === undefined) {
            high = Number.NEGATIVE_INFINITY;
            for (const value of column.top) if (value > high) high = value;
            this.column_heights.set(column, high);
        }
        return Math.max(stock_bottom_mm, high);
    }

    /** The finest column whose area holds `(x, y)` (half-open `[origin, origin + size)`). */
    public at(x: number, y: number): ColumnEntry | undefined {
        for (const level of this.levels_sorted) {
            const grid = this.grids.get(level);
            if (grid === undefined || !(grid.span_x > 0) || !(grid.span_y > 0)) {
                continue;
            }
            const u = Math.floor((x - grid.x) / grid.span_x + EPS);
            const v = Math.floor((y - grid.y) / grid.span_y + EPS);
            const entry = grid.rows.get(v)?.get(u);
            if (entry === undefined) {
                continue;
            }
            const c = entry.column;
            const i = (x - c.origin_x_mm) / c.pitch_mm;
            const j = (y - c.origin_y_mm) / c.pitch_mm;
            if (i > -EPS && j > -EPS && i < c.width - EPS && j < c.height - EPS) {
                return entry;
            }
        }
        return undefined;
    }

    /** Keys of every column whose area meets the rectangle `[x0, x1] x [y0, y1]` (closed). */
    public keys_touching(x0: number, y0: number, x1: number, y1: number): string[] {
        const keys: string[] = [];
        for (const level of this.levels_sorted) {
            const grid = this.grids.get(level);
            if (grid === undefined || !(grid.span_x > 0) || !(grid.span_y > 0)) {
                continue;
            }
            const u0 = Math.floor((x0 - grid.x) / grid.span_x - EPS);
            const u1 = Math.floor((x1 - grid.x) / grid.span_x + EPS);
            const v0 = Math.floor((y0 - grid.y) / grid.span_y - EPS);
            const v1 = Math.floor((y1 - grid.y) / grid.span_y + EPS);
            for (let v = v0; v <= v1; v += 1) {
                const row = grid.rows.get(v);
                if (row === undefined) continue;
                for (let u = u0; u <= u1; u += 1) {
                    const entry = row.get(u);
                    if (entry !== undefined) keys.push(entry.key);
                }
            }
        }
        return keys;
    }

    /** The exact sample at the lattice point `(x, y)` of whichever column holds it; NaN when none does. */
    private sample(x: number, y: number): number {
        const entry = this.at(x, y);
        if (entry === undefined) {
            return Number.NaN;
        }
        const c = entry.column;
        const fi = (x - c.origin_x_mm) / c.pitch_mm;
        const fj = (y - c.origin_y_mm) / c.pitch_mm;
        const i = Math.round(fi);
        const j = Math.round(fj);
        if (Math.abs(fi - i) > 1e-3 || Math.abs(fj - j) > 1e-3 || i >= c.width || j >= c.height) {
            return Number.NaN;
        }
        return c.top[j * c.width + i] ?? Number.NaN;
    }

    /**
     * The surface height at `(x, y)`: the sample of the column holding it, bilinear between that column's lattice
     * points (which may lie in the next column), weights renormalised over the corners that have material; NaN
     * where nothing covers the point or no corner has material.
     */
    public height_at(x: number, y: number): number {
        const entry = this.at(x, y);
        if (entry === undefined) {
            return Number.NaN;
        }
        const c = entry.column;
        const fi = (x - c.origin_x_mm) / c.pitch_mm;
        const fj = (y - c.origin_y_mm) / c.pitch_mm;
        const i0 = Math.floor(fi + EPS);
        const j0 = Math.floor(fj + EPS);
        const tx = Math.max(0, fi - i0);
        const ty = Math.max(0, fj - j0);
        // Same-level seams land on sample centres. For these fractions all other weights are below EPS.
        if (tx < EPS && ty < EPS && i0 < c.width && j0 < c.height) {
            return c.top[j0 * c.width + i0] ?? Number.NaN;
        }
        let sum = 0;
        let weight = 0;
        for (const [di, dj, w] of [[0, 0, (1 - tx) * (1 - ty)], [1, 0, tx * (1 - ty)], [0, 1, (1 - tx) * ty], [1, 1, tx * ty]] as const) {
            if (w < EPS) {
                continue;
            }
            const i = i0 + di;
            const j = j0 + dj;
            const value = i < c.width && j < c.height
                ? c.top[j * c.width + i] ?? Number.NaN
                : this.sample(c.origin_x_mm + i * c.pitch_mm, c.origin_y_mm + j * c.pitch_mm);
            if (!Number.isNaN(value)) {
                sum += value * w;
                weight += w;
            }
        }
        return weight > EPS ? sum / weight : Number.NaN;
    }

    /** The level of the column holding `(x, y)`, or undefined. */
    public level_at(x: number, y: number): number | undefined {
        return this.at(x, y)?.level;
    }

    /** The lattice origin (part frame, mm): tile (0, 0) of the finest level; `(0, 0)` while empty. */
    public lattice_origin(): [number, number] {
        const grid = this.levels_sorted[0] === undefined ? undefined : this.grids.get(this.levels_sorted[0]);
        return grid === undefined ? [0, 0] : [grid.x, grid.y];
    }
}

/** Height and neighbour queries one tile mesh needs (the index, or a stub in tests). */
export interface SurfaceSampler {
    /** Height of the surface at a part-frame point outside the tile (its far-side extra samples). */
    height_at(x: number, y: number): number;
    /** Level of the column at a part-frame point, undefined where there is none. */
    level_at(x: number, y: number): number | undefined;
    /** The lattice origin every level's samples are counted from (part frame, mm). */
    lattice_origin(): [number, number];
}

/** A sampler that knows no neighbours (a lone tile). */
export const NO_NEIGHBORS: SurfaceSampler = { height_at: () => Number.NaN, level_at: () => undefined, lattice_origin: () => [0, 0] };

/**
 * Makes the borders of a tile's vertex grid match coarser neighbours. `heights` is the `(cols + 1) x (rows + 1)`
 * grid drawn at `spacing_mm` from `(origin_x, origin_y)`; `level` is the tile's level and `full_pitch_mm` the
 * level-0 pitch. Vertices on a border whose neighbour is coarser by `d` levels and that do not lie on the
 * neighbour's lattice get the linear interpolation of the nearest lattice vertices on that border.
 */
export function stitch_borders(
    heights: Float32Array, cols: number, rows: number, origin_x: number, origin_y: number, spacing_mm: number,
    level: number, sampler: SurfaceSampler,
): number {
    const grid_w = cols + 1;
    const [lattice_x, lattice_y] = sampler.lattice_origin();
    let changed = 0;
    // Each border: vertex count, vertex index of step n, its point, the outward offset to probe the neighbour.
    const borders: [number, (n: number) => number, (n: number) => [number, number], number, number][] = [
        [rows + 1, n => n * grid_w, n => [origin_x, origin_y + n * spacing_mm], -1, 0],
        [rows + 1, n => n * grid_w + cols, n => [origin_x + cols * spacing_mm, origin_y + n * spacing_mm], 1, 0],
        [cols + 1, n => n, n => [origin_x + n * spacing_mm, origin_y], 0, -1],
        [cols + 1, n => rows * grid_w + n, n => [origin_x + n * spacing_mm, origin_y + rows * spacing_mm], 0, 1],
    ];
    for (const [count, index_of, point_of, ox, oy] of borders) {
        const half = spacing_mm / 2;
        for (let n = 0; n < count; n += 1) {
            const [x, y] = point_of(n);
            // Probe just outside the border, half a step along it so a corner is not ambiguous.
            const along = n < count - 1 ? half : -half;
            const probe_level = sampler.level_at(x + ox * half + (ox === 0 ? along : 0), y + oy * half + (oy === 0 ? along : 0));
            if (probe_level === undefined || probe_level <= level) {
                continue;
            }
            const d = 2 ** (probe_level - level);
            const coord = ox === 0 ? x - lattice_x : y - lattice_y;
            const phase = Math.round(coord / spacing_mm) % d;
            const r = (phase + d) % d;
            if (r === 0) {
                continue;
            }
            const lo = n - r;
            const hi = lo + d;
            if (lo < 0 || hi >= count) {
                continue;
            }
            const a = heights[index_of(lo)] ?? Number.NaN;
            const b = heights[index_of(hi)] ?? Number.NaN;
            if (Number.isNaN(a) || Number.isNaN(b)) {
                continue;
            }
            heights[index_of(n)] = a + (b - a) * (r / d);
            changed += 1;
        }
    }
    return changed;
}
