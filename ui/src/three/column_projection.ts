// Ours
import { column_key, parse_column_key } from '../format/tile_columns';
import type { TileColumn } from '../format/tile_columns';

interface Entry {
    level: number;
    column: TileColumn;
}

interface Node {
    layers: Entry[];
    children: (Node | undefined)[];
}

interface Projected {
    column: TileColumn;
    sources: Entry[];
}

interface Cell {
    entries: Map<string, Entry>;
    projected: Map<string, Projected>;
}

/** Coarsest level with a multi-tile hierarchy within a 256-ray level-zero cell. */
const ROOT_LEVEL = 3;
const TILE_EDGE = 32;
/** Value outside the supported signed levels, for samples without a top surface. */
export const NO_TOP_LEVEL = 127;

/** Edge of a native tile in rays. Levels above the root have the same footprint and fewer samples. */
function tile_edge(level: number): number {
    return TILE_EDGE * 2 ** (ROOT_LEVEL - Math.max(ROOT_LEVEL, level));
}

/** The two-dimensional projection is independent of ray-axis layers. */
export class ColumnProjection {
    private readonly cells = new Map<string, Cell>();

    /** Clears the raw sources and their projected columns. */
    public clear(): void {
        this.cells.clear();
    }

    /** Updates only the cells whose original, layer-merged Z columns changed. */
    public apply(changes: ReadonlyMap<string, TileColumn | null>, base_pitch_mm: number): Map<string, TileColumn | null> {
        const output = new Map<string, TileColumn | null>();
        const dirty = new Set<string>();
        for (const [key, column] of changes) {
            const { u, v, level } = parse_column_key(key);
            const scale = 2 ** (ROOT_LEVEL - Math.min(ROOT_LEVEL, level));
            const cell_key = `${Math.floor(u / scale)}/${Math.floor(v / scale)}`;
            const existing = this.cells.get(cell_key);
            if (column === null && !existing?.entries.delete(key)) {
                output.set(key, null);
                continue;
            }
            if (column !== null) {
                const edge = tile_edge(level);
                if (column.width !== edge || column.height !== edge
                    || Math.abs(column.pitch_mm - base_pitch_mm * 2 ** level) > 1e-8 * column.pitch_mm) {
                    output.set(key, column);
                    continue;
                }
                const cell = existing ?? { entries: new Map(), projected: new Map() };
                cell.entries.set(key, { level, column });
                this.cells.set(cell_key, cell);
            }
            dirty.add(cell_key);
        }
        for (const key of dirty) {
            const cell = this.cells.get(key);
            if (cell === undefined) continue;
            const next = project_cell(cell, base_pitch_mm);
            for (const previous of cell.projected.keys()) {
                if (!next.has(previous)) output.set(previous, null);
            }
            for (const [key, projection] of next) {
                if (cell.projected.get(key)?.column !== projection.column) output.set(key, projection.column);
            }
            cell.projected = next;
            if (cell.entries.size === 0) this.cells.delete(key);
        }
        return output;
    }
}

/** Constructs the footprint tree for one cell and renders each nonoverlapping leaf on its own grid. */
function project_cell(cell: Cell, base_pitch_mm: number): Map<string, Projected> {
    const next = new Map<string, Projected>();
    const first = cell.entries.values().next().value;
    if (first === undefined) return next;
    const root: Node = { layers: [], children: [] };
    const source_side = first.column.width * first.column.pitch_mm;
    const x0 = first.column.origin_x_mm - first.column.u * source_side;
    const y0 = first.column.origin_y_mm - first.column.v * source_side;
    const cell_scale = 2 ** (ROOT_LEVEL - Math.min(first.level, ROOT_LEVEL));
    const u0 = Math.floor(first.column.u / cell_scale);
    const v0 = Math.floor(first.column.v / cell_scale);
    for (const entry of cell.entries.values()) {
        let node = root;
        for (let shift = ROOT_LEVEL - entry.level - 1; shift >= 0; shift -= 1) {
            const child = ((entry.column.u >> shift) & 1) + 2 * ((entry.column.v >> shift) & 1);
            node = node.children[child] ?? (node.children[child] = { layers: [], children: [] });
        }
        node.layers.push(entry);
    }

    /** Walks only source paths and the coarser coverage between those paths. */
    function visit(node: Node | undefined, inherited: Entry[], u: number, v: number, level: number): void {
        const layers = node?.layers ?? [];
        const sources = layers.length === 0 ? inherited : [...inherited, ...layers].sort((a, b) => b.level - a.level);
        if (node !== undefined && node.children.length > 0) {
            for (let child = 0; child < 4; child += 1) {
                visit(node.children[child], sources, u * 2 + child % 2, v * 2 + (child >> 1), level - 1);
            }
        } else if (sources.length > 0) {
            const source_level = sources.at(-1)?.level ?? level;
            const output_level = level === ROOT_LEVEL ? source_level : level;
            const key = column_key({ axis: 'z', level: output_level, u, v, w: 0 });
            const previous = cell.projected.get(key);
            if (previous?.sources.length === sources.length && sources.every((source, i) => previous.sources[i] === source)) {
                next.set(key, previous);
            } else {
                const exact = sources.length === 1 && sources[0]?.level === output_level;
                const origin = { x: x0, y: y0 };
                const column = exact && sources[0] !== undefined ? sources[0].column
                    : compose({ sources, u, v, output_level, source_level, base_pitch_mm, origin });
                next.set(key, { column, sources });
            }
        }
    }

    visit(root, [], u0, v0, ROOT_LEVEL);
    return next;
}

interface Composition {
    sources: Entry[];
    u: number;
    v: number;
    output_level: number;
    source_level: number;
    base_pitch_mm: number;
    origin: { x: number; y: number };
}

/** Collapses all contributing vertical layers using highest top and lowest bottom. */
function compose(input: Composition): TileColumn {
    const { sources, u, v, output_level, source_level, base_pitch_mm, origin } = input;
    const width = tile_edge(output_level);
    const pitch_mm = base_pitch_mm * 2 ** output_level;
    const origin_x_mm = origin.x + u * width * pitch_mm;
    const origin_y_mm = origin.y + v * width * pitch_mm;
    const top = new Float32Array(width ** 2).fill(Number.NaN);
    const bottom = new Float32Array(width ** 2).fill(Number.NaN);
    const material = new Uint8Array(width ** 2);
    const top_levels = new Int8Array(width ** 2).fill(NO_TOP_LEVEL);
    let version = 0;
    for (const { column, level } of sources) {
        version = Math.max(version, column.version);
        for (let j = 0; j < width; j += 1) {
            const source_y = Math.floor((origin_y_mm + j * pitch_mm - column.origin_y_mm) / column.pitch_mm + 1e-6);
            if (source_y < 0 || source_y >= column.height) continue;
            for (let i = 0; i < width; i += 1) {
                const source_x = Math.floor((origin_x_mm + i * pitch_mm - column.origin_x_mm) / column.pitch_mm + 1e-6);
                if (source_x < 0 || source_x >= column.width) continue;
                const from = source_y * column.width + source_x;
                const to = j * width + i;
                const high = column.top[from] ?? Number.NaN;
                const low = column.bottom[from] ?? Number.NaN;
                if (Number.isFinite(high) && !(high < (top[to] ?? Number.NaN))) {
                    top[to] = high;
                    material[to] = column.material?.[from] ?? 0;
                    top_levels[to] = level;
                }
                if (Number.isFinite(low) && !(low > (bottom[to] ?? Number.NaN))) bottom[to] = low;
            }
        }
    }
    return { u, v, width, height: width, pitch_mm, origin_x_mm, origin_y_mm, top, bottom, material, version, source_level, top_levels };
}
