// External
import { Color } from 'three';

// Ours
import type { TileColumn } from '../format/tile_columns';

/** Linear RGB per `MaterialId` byte; `fallback` for bytes the table does not know. */
export interface MaterialPalette {
    /** Colour of each known byte. */
    colors: ReadonlyMap<number, Color>;
    /** Colour of unknown bytes. */
    fallback: Color;
    wood_top?: number;
}

/** A palette from sRGB triples (the server's material table). */
export function make_palette(entries: readonly { material_index: number; color_srgb: readonly number[] }[], fallback_hex: number): MaterialPalette {
    const colors = new Map<number, Color>();
    for (const entry of entries) {
        const [r = 0, g = 0, b = 0] = entry.color_srgb;
        colors.set(entry.material_index, new Color().setHex((r << 16) | (g << 8) | b));
    }
    return { colors, fallback: new Color().setHex(fallback_hex) };
}

/** Fresh fibres below the original face are paler than the finished stock. */
export function surface_color(palette: MaterialPalette, index: number, height?: number): Color {
    const base = palette.colors.get(index) ?? palette.fallback;
    return height !== undefined && palette.wood_top !== undefined && height < palette.wood_top - .01
        ? base.clone().lerp(fresh_wood, .63) : base;
}
const fresh_wood = new Color(0xffe6af);

/** Writes the colour of the column's sample (`i`, `j`), clamped into the tile, at vertex `vertex` of `target`. */
export function write_color(
    target: Float32Array, vertex: number, palette: MaterialPalette, column: TileColumn, i: number, j: number, height?: number,
): void {
    const x = Math.min(Math.max(i, 0), column.width - 1);
    const y = Math.min(Math.max(j, 0), column.height - 1);
    const color = surface_color(palette, column.material?.[y * column.width + x] ?? 0, height);
    target[vertex * 3] = color.r;
    target[vertex * 3 + 1] = color.g;
    target[vertex * 3 + 2] = color.b;
}

/** How far below the cut the cap lies, so the clipping plane at the same height keeps it, mm. */
export const CAP_DEPTH_MM = 0.001;

/**
 * The cells of a tile (drawn every `step` samples) that the layer view cuts through at `height_mm`: those whose
 * corners all have material above the height and none starting above it. Returns each cell's `[i, j]` in drawn
 * cells. A heightfield only knows the lowest bottom and highest top, so voids between them read as solid.
 */
export function cut_cells(column: TileColumn, heights: Float32Array, step: number, height_mm: number): [number, number][] {
    const cols = column.width / step;
    const rows = column.height / step;
    const grid_w = cols + 1;
    const is_cut = (i: number, j: number): boolean => {
        const top = heights[j * grid_w + i] ?? Number.NaN;
        const sample = Math.min(j * step, column.height - 1) * column.width + Math.min(i * step, column.width - 1);
        const bottom = column.bottom[sample] ?? Number.NaN;
        return top > height_mm && !(bottom >= height_mm);
    };
    const cells: [number, number][] = [];
    for (let j = 0; j < rows; j += 1) {
        for (let i = 0; i < cols; i += 1) {
            if (is_cut(i, j) && is_cut(i + 1, j) && is_cut(i + 1, j + 1) && is_cut(i, j + 1)) {
                cells.push([i, j]);
            }
        }
    }
    return cells;
}
