// External
import { BufferAttribute, BufferGeometry, DynamicDrawUsage, Group, Mesh, Sphere } from 'three';
import type { Material } from 'three';

// Ours
import type { TileColumn } from '../format/tile_columns';
import { NO_MORPH_T0 } from './tile_geomorph';
import { stitch_borders } from './tile_seams';
import type { SurfaceSampler } from './tile_seams';
import { CAP_DEPTH_MM, cut_cells, surface_color, write_color } from './tile_surface';
import type { MaterialPalette } from './tile_surface';
import { tile_plane } from './tile_planes';
import type { TilePlane, TilePlaneBatch } from './tile_planes';
import { geometry_buffer_bytes } from './resource_bytes';

/** How one tile is drawn: its level, the decimation step and the surface it morphs from. */
export interface TileDrawOptions {
    /** Level of the tile (seams compare it with the neighbours'). */
    level: number;
    /** Draw every `step`-th sample (client decimation); 1 draws all. Must divide the tile size. */
    step: number;
    /** The surface the tile replaces, sampled at a part-frame point (NaN: none there); null for no geomorph. */
    old_surface: ((x: number, y: number) => number) | null;
    /** Geomorph start, ms on the view clock. */
    morph_t0: number;
    /** Per-material vertex colours; absent: the mesh material's one colour. */
    palette?: MaterialPalette | null;
}

/** A lone level-0 tile drawn in full without geomorph. */
export const PLAIN_DRAW: TileDrawOptions = { level: 0, step: 1, old_surface: null, morph_t0: NO_MORPH_T0 };

/** The float array of attribute `name`: reused while it is large enough, else replaced by one with 25 % headroom. */
function ensure_attribute(geometry: BufferGeometry, name: string, length: number, item_size: number): Float32Array {
    const existing = geometry.getAttribute(name);
    if (existing instanceof BufferAttribute && existing.array.length >= length) {
        existing.needsUpdate = true;
        return existing.array as Float32Array;
    }
    const capacity = Math.ceil(length / item_size * 1.25) * item_size;
    const array = new Float32Array(capacity);
    const attribute = new BufferAttribute(array, item_size);
    attribute.setUsage(DynamicDrawUsage);
    geometry.setAttribute(name, attribute);
    return array;
}

/**
 * Sets the bounding sphere of a tile's geometry from the column's extent. Three.js would otherwise compute it
 * once from the whole buffer: NaN for an empty skirt (a tile with no walls) and stale after in-place updates.
 */
function set_bounds(geometry: BufferGeometry, column: TileColumn, low_mm: number, high_mm: number): void {
    const half_w = column.width * column.pitch_mm / 2;
    const half_h = column.height * column.pitch_mm / 2;
    const sphere = geometry.boundingSphere ?? new Sphere();
    sphere.center.set(column.origin_x_mm + half_w, column.origin_y_mm + half_h, (low_mm + high_mm) / 2);
    sphere.radius = Math.hypot(half_w, half_h, (high_mm - low_mm) / 2) + column.pitch_mm;
    geometry.boundingSphere = sphere;
}

/** A reusable index buffer of at least `capacity` entries (replaced with 25 % headroom when too small). */
function ensure_index(geometry: BufferGeometry, capacity: number): Uint32Array {
    const existing = geometry.getIndex();
    if (existing !== null && existing.array.length >= capacity) {
        existing.needsUpdate = true;
        return existing.array as Uint32Array;
    }
    const array = new Uint32Array(Math.ceil(capacity * 1.25));
    const attribute = new BufferAttribute(array, 1);
    attribute.setUsage(DynamicDrawUsage);
    geometry.setIndex(attribute);
    return array;
}

/** The step actually usable for a column: `step` when it divides both sides, else 1. */
export function usable_step(column: TileColumn, step: number): number {
    return step > 1 && column.width % step === 0 && column.height % step === 0 ? step : 1;
}

/**
 * The vertex heights of a tile drawn every `step` samples: `(cols + 1) x (rows + 1)`, the far row and column read
 * from the neighbouring surface (any level) so no seam shows between tiles. NaN where there is no material.
 */
export function tile_heights(column: TileColumn, sampler: SurfaceSampler, step: number, reusable?: Float32Array): Float32Array {
    const cols = column.width / step;
    const rows = column.height / step;
    const grid_w = cols + 1;
    const count = grid_w * (rows + 1);
    const heights = reusable?.length === count ? reusable : new Float32Array(count);
    const spacing = column.pitch_mm * step;
    for (let j = 0; j < rows; j += 1) {
        const offset = j * grid_w;
        const source = j * step * column.width;
        for (let i = 0; i < cols; i += 1) {
            heights[offset + i] = column.top[source + i * step] ?? Number.NaN;
        }
        heights[offset + cols] = sampler.height_at(column.origin_x_mm + cols * spacing, column.origin_y_mm + j * spacing);
    }
    for (let i = 0; i <= cols; i += 1) {
        heights[rows * grid_w + i] = sampler.height_at(column.origin_x_mm + i * spacing, column.origin_y_mm + rows * spacing);
    }
    return heights;
}

/** The meshes of one tile: the top surface, the vertical skirt down to the stock bottom and the layer-view cut. */
export class TileMesh {
    /** Parent of both meshes. */
    public readonly group: Group = new Group();
    private readonly top_geometry: BufferGeometry = new BufferGeometry();
    private readonly wall_geometry: BufferGeometry = new BufferGeometry();
    private readonly cap_geometry: BufferGeometry = new BufferGeometry();
    private readonly top_mesh: Mesh;
    private readonly wall_mesh: Mesh;
    private readonly cap_mesh: Mesh;
    private plane: TilePlane | null = null;
    private drawn: { column: TileColumn; heights: Float32Array; palette: MaterialPalette | null } | null = null;
    /** Step the tile was last drawn with. */
    public step = 1;

    /** Creates empty meshes sharing `material`. */
    public constructor(material: Material, private readonly planes?: TilePlaneBatch) {
        this.group.matrixAutoUpdate = false;
        this.top_geometry.setDrawRange(0, 0);
        this.wall_geometry.setDrawRange(0, 0);
        this.cap_geometry.setDrawRange(0, 0);
        this.top_mesh = new Mesh(this.top_geometry, material);
        this.wall_mesh = new Mesh(this.wall_geometry, material);
        this.cap_mesh = new Mesh(this.cap_geometry, material);
        for (const mesh of [this.top_mesh, this.wall_mesh, this.cap_mesh]) {
            mesh.matrixAutoUpdate = false;
            mesh.receiveShadow = true;
            mesh.visible = false;
            this.group.add(mesh);
        }
    }

    /** Geometry bytes of the three meshes (the shared plane instances excluded). */
    public get bytes(): number {
        return geometry_buffer_bytes(this.group);
    }

    /** Number of triangles drawn (top surface and skirt). */
    public get triangle_count(): number {
        return (this.top_geometry.drawRange.count + this.wall_geometry.drawRange.count) / 3;
    }

    /** The top surface geometry (tests and diagnostics). */
    public get top(): BufferGeometry {
        return this.top_geometry;
    }

    /** The skirt geometry (tests and diagnostics). */
    public get walls(): BufferGeometry {
        return this.wall_geometry;
    }

    /** The filled cross-section geometry (tests and diagnostics). */
    public get cap(): BufferGeometry {
        return this.cap_geometry;
    }

    /** Fills the cross-section at the layer-view height (`null`: none), from the last drawn surface. */
    public set_cap(height_mm: number | null): void {
        const drawn = this.drawn;
        if (height_mm === null || drawn === null) {
            this.cap_geometry.setDrawRange(0, 0);
            this.cap_mesh.visible = false;
            return;
        }
        const { column, heights, palette } = drawn;
        const spacing = column.pitch_mm * this.step;
        const cells = cut_cells(column, heights, this.step, height_mm);
        const positions = ensure_attribute(this.cap_geometry, 'position', cells.length * 12, 3);
        const normals = ensure_attribute(this.cap_geometry, 'normal', cells.length * 12, 3);
        const old_z = ensure_attribute(this.cap_geometry, 'old_z', cells.length * 4, 1);
        const morph_t0 = ensure_attribute(this.cap_geometry, 'morph_t0', cells.length * 4, 1);
        const colors = palette === null ? null : ensure_attribute(this.cap_geometry, 'color', cells.length * 12, 3);
        const indices = ensure_index(this.cap_geometry, cells.length * 6);
        const z = height_mm - CAP_DEPTH_MM;
        for (const [n, [i, j]] of cells.entries()) {
            for (const [e, [di, dj]] of ([[0, 0], [1, 0], [1, 1], [0, 1]] as const).entries()) {
                const vertex = n * 4 + e;
                positions.set([column.origin_x_mm + (i + di) * spacing, column.origin_y_mm + (j + dj) * spacing, z], vertex * 3);
                normals.set([0, 0, 1], vertex * 3);
                old_z[vertex] = z;
                morph_t0[vertex] = NO_MORPH_T0;
                if (colors !== null && palette !== null) {
                    write_color(colors, vertex, palette, column, i * this.step, j * this.step, z);
                }
            }
            const base = n * 4;
            indices.set([base, base + 1, base + 2, base, base + 2, base + 3], n * 6);
        }
        this.cap_geometry.setDrawRange(0, cells.length * 6);
        this.cap_mesh.visible = cells.length > 0;
        set_bounds(this.cap_geometry, column, z, z);
    }

    /** Rebuilds both geometries in place from `column`; buffers are reused while the tile size is unchanged. */
    public update(column: TileColumn, sampler: SurfaceSampler, stock_bottom_mm: number, options: TileDrawOptions = PLAIN_DRAW): void {
        const step = usable_step(column, options.step);
        this.group.userData.sample_spacing_mm = column.pitch_mm * step;
        this.step = step;
        const cols = column.width / step;
        const rows = column.height / step;
        const spacing = column.pitch_mm * step;
        const heights = tile_heights(column, sampler, step, this.drawn?.heights);
        stitch_borders(heights, cols, rows, column.origin_x_mm, column.origin_y_mm, spacing, options.level + Math.log2(step), sampler);
        this.plane = this.planes !== undefined && options.old_surface === null ? tile_plane(column, heights, step) : null;
        const palette = options.palette ?? null;
        this.drawn = { column, heights, palette };
        const valid = this.plane !== null && this.planes?.is_drawing === true
            ? this.build_flat_top(this.plane, column, step, palette)
            : this.build_top(column, heights, step, options);
        // The shader can move transitioning vertices beyond the new tile's bounds.
        this.top_mesh.frustumCulled = options.old_surface === null;
        this.wall_mesh.frustumCulled = options.old_surface === null;
        this.build_walls(column, sampler, valid, heights, stock_bottom_mm, step, options);
        let high_mm = Math.max(this.plane?.z_mm ?? stock_bottom_mm, stock_bottom_mm);
        if (this.plane === null) {
            for (const value of heights) if (value > high_mm) high_mm = value;
        }
        for (const geometry of [this.top_geometry, this.wall_geometry]) {
            set_bounds(geometry, column, Math.min(stock_bottom_mm, high_mm), high_mm);
        }
    }

    /** Four coplanar vertices are sufficient for picking and for a top that leaves the instanced draw. */
    private build_flat_top(plane: TilePlane, column: TileColumn, step: number, palette: MaterialPalette | null): Uint8Array {
        const geometry = this.top_geometry;
        const positions = ensure_attribute(geometry, 'position', 12, 3);
        const normals = ensure_attribute(geometry, 'normal', 12, 3);
        const old_z = ensure_attribute(geometry, 'old_z', 4, 1);
        const morph_t0 = ensure_attribute(geometry, 'morph_t0', 4, 1);
        const colors = palette === null ? null : ensure_attribute(geometry, 'color', 12, 3);
        const indices = ensure_index(geometry, 6);
        for (let vertex = 0; vertex < 4; vertex += 1) {
            positions[vertex * 3] = column.origin_x_mm + (vertex % 2) * plane.width_mm;
            positions[vertex * 3 + 1] = column.origin_y_mm + Math.floor(vertex / 2) * plane.height_mm;
            positions[vertex * 3 + 2] = plane.z_mm;
            normals.set([0, 0, 1], vertex * 3);
            old_z[vertex] = plane.z_mm;
            morph_t0[vertex] = NO_MORPH_T0;
            if (palette !== null && colors !== null) write_color(colors, vertex, palette, column, 0, 0, plane.z_mm);
        }
        indices.set([0, 1, 3, 0, 3, 2]);
        geometry.setDrawRange(0, 6);
        this.top_mesh.visible = true;
        const cols = column.width / step;
        const rows = column.height / step;
        const spacing = column.pitch_mm * step;
        const valid_cols = Math.round(plane.width_mm / spacing);
        const valid_rows = Math.round(plane.height_mm / spacing);
        const valid = new Uint8Array(cols * rows);
        for (let row = 0; row < valid_rows; row += 1) valid.fill(1, row * cols, row * cols + valid_cols);
        return valid;
    }

    /** Builds the indexed top when per-sample heights, colours or transition weights matter. */
    private build_top(column: TileColumn, heights: Float32Array, step: number, options: TileDrawOptions): Uint8Array {
        const cols = column.width / step;
        const rows = column.height / step;
        const spacing = column.pitch_mm * step;
        const grid_w = cols + 1;
        const grid_h = rows + 1;
        const vertex_count = grid_w * grid_h;
        const positions = ensure_attribute(this.top_geometry, 'position', vertex_count * 3, 3);
        const normals = ensure_attribute(this.top_geometry, 'normal', vertex_count * 3, 3);
        const old_z = ensure_attribute(this.top_geometry, 'old_z', vertex_count, 1);
        const morph_t0 = ensure_attribute(this.top_geometry, 'morph_t0', vertex_count, 1);
        const palette = options.palette ?? null;
        const colors = palette === null ? null : ensure_attribute(this.top_geometry, 'color', vertex_count * 3, 3);
        const at = (i: number, j: number, fallback: number): number => {
            const value = i < 0 || j < 0 || i >= grid_w || j >= grid_h ? Number.NaN : heights[j * grid_w + i] ?? Number.NaN;
            return Number.isNaN(value) ? fallback : value;
        };
        for (let j = 0; j < grid_h; j += 1) {
            for (let i = 0; i < grid_w; i += 1) {
                const n = j * grid_w + i;
                const k = n * 3;
                const z = heights[n] ?? Number.NaN;
                const center = Number.isNaN(z) ? 0 : z;
                const dx = (at(i + 1, j, center) - at(i - 1, j, center)) / (2 * spacing);
                const dy = (at(i, j + 1, center) - at(i, j - 1, center)) / (2 * spacing);
                const inverse_length = 1 / Math.sqrt(dx * dx + dy * dy + 1);
                const x = column.origin_x_mm + i * spacing;
                const y = column.origin_y_mm + j * spacing;
                positions[k] = x;
                positions[k + 1] = y;
                positions[k + 2] = center;
                normals[k] = -dx * inverse_length;
                normals[k + 1] = -dy * inverse_length;
                normals[k + 2] = inverse_length;
                const old = options.old_surface?.(x, y) ?? Number.NaN;
                old_z[n] = Number.isNaN(old) ? center : old;
                morph_t0[n] = options.morph_t0;
                if (colors !== null && palette !== null) {
                    write_color(colors, n, palette, column, i * step, j * step, center);
                }
            }
        }
        const valid = new Uint8Array(cols * rows);
        const indices = ensure_index(this.top_geometry, cols * rows * 6);
        let used = 0;
        for (let j = 0; j < rows; j += 1) {
            for (let i = 0; i < cols; i += 1) {
                const a = j * grid_w + i;
                const b = a + 1;
                const d = a + grid_w;
                const c = d + 1;
                if (Number.isNaN(heights[a]) || Number.isNaN(heights[b])
                    || Number.isNaN(heights[c]) || Number.isNaN(heights[d])) continue;
                valid[j * cols + i] = 1;
                indices[used] = a; indices[used + 1] = b; indices[used + 2] = c;
                indices[used + 3] = a; indices[used + 4] = c; indices[used + 5] = d;
                used += 6;
            }
        }
        this.top_geometry.setDrawRange(0, used);
        this.top_mesh.visible = used > 0;
        return valid;
    }

    /** Builds the skirt: a vertical quad under every solid cell edge that borders empty space or the stock edge. */
    private build_walls(
        column: TileColumn, sampler: SurfaceSampler, valid: Uint8Array, heights: Float32Array, stock_bottom_mm: number,
        step: number, options: TileDrawOptions,
    ): void {
        const cols = column.width / step;
        const rows = column.height / step;
        const spacing = column.pitch_mm * step;
        const grid_w = cols + 1;
        const half = spacing / 2;
        const mid_x = column.origin_x_mm + column.width * column.pitch_mm / 2;
        const mid_y = column.origin_y_mm + column.height * column.pitch_mm / 2;
        const has_left = sampler.level_at(column.origin_x_mm - half, mid_y) !== undefined;
        const has_down = sampler.level_at(mid_x, column.origin_y_mm - half) !== undefined;
        if (has_left && has_down && this.plane?.width_mm === cols * spacing && this.plane.height_mm === rows * spacing) {
            this.wall_geometry.setDrawRange(0, 0);
            this.wall_mesh.visible = false;
            return;
        }
        const is_solid = (i: number, j: number): boolean => {
            if (i < 0) {
                return has_left;
            }
            if (j < 0) {
                return has_down;
            }
            if (i >= cols || j >= rows) {
                return true;
            }
            return valid[j * cols + i] === 1;
        };
        // Each wall: [from corner i, from corner j, to corner i, to corner j, normal x, normal y].
        const walls: number[] = [];
        for (let j = 0; j < rows; j += 1) {
            for (let i = 0; i < cols; i += 1) {
                if (valid[j * cols + i] !== 1) {
                    continue;
                }
                if (!is_solid(i, j - 1)) {
                    walls.push(i, j, i + 1, j, 0, -1);
                }
                if (!is_solid(i + 1, j)) {
                    walls.push(i + 1, j, i + 1, j + 1, 1, 0);
                }
                if (!is_solid(i, j + 1)) {
                    walls.push(i + 1, j + 1, i, j + 1, 0, 1);
                }
                if (!is_solid(i - 1, j)) {
                    walls.push(i, j + 1, i, j, -1, 0);
                }
            }
        }
        const count = walls.length / 6;
        this.wall_geometry.setDrawRange(0, count * 6);
        this.wall_mesh.visible = count > 0;
        if (count === 0) return;
        const positions = ensure_attribute(this.wall_geometry, 'position', count * 4 * 3, 3);
        const normals = ensure_attribute(this.wall_geometry, 'normal', count * 4 * 3, 3);
        const old_z = ensure_attribute(this.wall_geometry, 'old_z', count * 4, 1);
        const morph_t0 = ensure_attribute(this.wall_geometry, 'morph_t0', count * 4, 1);
        const palette = options.palette ?? null;
        const colors = palette === null ? null : ensure_attribute(this.wall_geometry, 'color', count * 4 * 3, 3);
        const indices = ensure_index(this.wall_geometry, count * 6);
        for (let n = 0; n < count; n += 1) {
            // Indexed reads: no per-wall slice array.
            const w = n * 6;
            const nx = walls[w + 4] ?? 0;
            const ny = walls[w + 5] ?? 0;
            const ends: [number, number][] = [[walls[w] ?? 0, walls[w + 1] ?? 0], [walls[w + 2] ?? 0, walls[w + 3] ?? 0]];
            for (const [e, [ci, cj]] of ends.entries()) {
                const z = heights[cj * grid_w + ci] ?? 0;
                const x = column.origin_x_mm + ci * spacing;
                const y = column.origin_y_mm + cj * spacing;
                const old = options.old_surface?.(x, y) ?? Number.NaN;
                for (const [layer, value] of [z, stock_bottom_mm].entries()) {
                    const vertex = n * 4 + e * 2 + layer;
                    const v = vertex * 3;
                    positions[v] = x;
                    positions[v + 1] = y;
                    positions[v + 2] = value;
                    normals[v] = nx;
                    normals[v + 1] = ny;
                    normals[v + 2] = 0;
                    old_z[vertex] = layer === 0 && !Number.isNaN(old) ? old : value;
                    morph_t0[vertex] = options.morph_t0;
                    if (colors !== null && palette !== null) {
                        // The wall takes the material of the solid cell it bounds (the corner towards its inside).
                        write_color(colors, vertex, palette, column, (ci - (nx > 0 ? 1 : 0)) * step, (cj - (ny > 0 ? 1 : 0)) * step);
                    }
                }
            }
            const base = n * 4;
            const k = n * 6;
            indices[k] = base; indices[k + 1] = base + 1; indices[k + 2] = base + 3;
            indices[k + 3] = base; indices[k + 4] = base + 3; indices[k + 5] = base + 2;
        }
    }

    /** Draws both meshes with `material` (resolution map on or off). */
    public set_material(material: Material): void {
        for (const child of this.group.children) {
            (child as Mesh).material = material;
        }
        const palette = material.vertexColors ? this.drawn?.palette : null;
        const color = this.plane !== null && palette != null
            ? surface_color(palette, this.plane.material_index, this.plane.z_mm) : undefined;
        this.planes?.set(this.top_mesh, this.plane, color);
    }

    /** Keeps this tile's own top for level transitions, which offset the tile group. */
    public release_plane(): void {
        this.planes?.remove(this.top_mesh);
    }

    /** Frees both geometries. */
    public dispose(): void {
        this.release_plane();
        this.top_geometry.dispose();
        this.wall_geometry.dispose();
        this.cap_geometry.dispose();
        this.group.clear();
    }
}
