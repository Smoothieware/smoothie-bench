// Ours
import type { LoadedTile } from '../services/heightfield_protocol';

/** A parsed tile id `axis/level/u/v/w`. */
export interface TileId {
    /** Axis letter (`z` for the heightfields the view draws). */
    axis: string;
    /** Resolution level. */
    level: number;
    /** Tile index along u. */
    u: number;
    /** Tile index along v. */
    v: number;
    /** Layer index along the ray axis (a Z column may have several). */
    w: number;
}

/** Parses `z/-4/3/17/0`; `null` when malformed. */
export function parse_tile_id(text: string): TileId | null {
    const parts = text.split('/');
    if (parts.length !== 5 || !/^[xyz]$/.test(parts[0] ?? '') || !/^-?\d+$/.test(parts[1] ?? '')
        || !parts.slice(2).every(part => /^\d+$/.test(part))) {
        return null;
    }
    const [, level, u, v, w] = parts.map(Number);
    return { axis: parts[0] ?? 'z', level: level ?? 0, u: u ?? 0, v: v ?? 0, w: w ?? 0 };
}

/**
 * The column key of a tile: layers `w` of the same (u, v) and level merge into one surface. Level 0 is `u/v`; a
 * coarser level is `u/v@level`, because tile indices of different levels cover different places.
 */
export function column_key(id: TileId): string {
    return id.level === 0 ? `${id.u}/${id.v}` : `${id.u}/${id.v}@${id.level}`;
}

/** Parses a column key `u/v` or `u/v@level`. */
export function parse_column_key(key: string): { u: number; v: number; level: number } {
    const [place = '', level_text] = key.split('@');
    const [u, v] = place.split('/').map(Number);
    return { u: u ?? 0, v: v ?? 0, level: level_text === undefined ? 0 : Number(level_text) };
}

/** The key of the column `du`, `dv` tiles away at the same level. */
export function neighbor_key(key: string, du: number, dv: number): string {
    const { u, v, level } = parse_column_key(key);
    return column_key({ axis: 'z', level, u: u + du, v: v + dv, w: 0 });
}

/** The merged surface of one (u, v) column. */
export interface TileColumn {
    /** Tile index along u. */
    u: number;
    /** Tile index along v. */
    v: number;
    /** Samples along u. */
    width: number;
    /** Samples along v. */
    height: number;
    /** Sample spacing, mm. */
    pitch_mm: number;
    /** Part-frame X of the first sample, mm. */
    origin_x_mm: number;
    /** Part-frame Y of the first sample, mm. */
    origin_y_mm: number;
    /** Highest surface over the layers; NaN where no layer has material. */
    top: Float32Array;
    /** Lowest surface over the layers; NaN where unknown. */
    bottom: Float32Array;
    /** `MaterialId` byte of the highest surface per sample (0: none or unknown). */
    material?: Uint8Array;
    /** Source lattice level of each visible top sample in a mixed-level projection. */
    top_levels?: Int8Array;
    /** Finest source level of a projected footprint. */
    source_level?: number;
    /** Highest tile version among the layers. */
    version: number;
}

/**
 * Merges the layers of a column: per sample the maximum top and the minimum bottom, ignoring NaN. Layers of one
 * column may sit at different levels (adaptive resolution, spec 12): the finest layer sets the grid and coarser
 * layers are sampled nearest-neighbour onto it (coarse rays are an exact subset of fine rays, so a coarse sample
 * covers a 2^d by 2^d block). Layers that do not divide the finest grid evenly are ignored.
 */
export function combine_layers(u: number, v: number, layers: readonly LoadedTile[]): TileColumn | null {
    let first = layers[0];
    if (first === undefined) {
        return null;
    }
    for (const layer of layers) {
        if (layer.width > first.width) {
            first = layer;
        }
    }
    const finest = first;
    const aligned = layers.filter(layer => layer.width > 0 && layer.height > 0
        && finest.width % layer.width === 0 && finest.height % layer.height === 0
        && finest.width / layer.width === finest.height / layer.height);
    const count = finest.width * finest.height;
    const top = new Float32Array(count).fill(Number.NaN);
    const bottom = new Float32Array(count).fill(Number.NaN);
    const material = new Uint8Array(count);
    let version = 0;
    for (const layer of aligned) {
        version = Math.max(version, layer.version);
        const factor = finest.width / layer.width;
        for (let i = 0; i < count; i += 1) {
            const source = factor === 1 ? i
                : Math.floor(Math.floor(i / finest.width) / factor) * layer.width + Math.floor((i % finest.width) / factor);
            const t = layer.top[source] ?? Number.NaN;
            const b = layer.bottom[source] ?? Number.NaN;
            if (!Number.isNaN(t) && (Number.isNaN(top[i] ?? Number.NaN) || t > (top[i] ?? 0))) {
                top[i] = t;
                material[i] = layer.material?.[source] ?? 0;
            }
            if (!Number.isNaN(b) && (Number.isNaN(bottom[i] ?? Number.NaN) || b < (bottom[i] ?? 0))) {
                bottom[i] = b;
            }
        }
    }
    return {
        u, v, width: first.width, height: first.height, pitch_mm: first.pitch_mm,
        origin_x_mm: first.origin_x_mm, origin_y_mm: first.origin_y_mm, top, bottom, material, version,
    };
}
