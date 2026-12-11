// External
import { Color, DynamicDrawUsage, InstancedMesh, Matrix4, MeshStandardMaterial, PlaneGeometry } from 'three';
import type { Group, Mesh } from 'three';

// Ours
import type { TileColumn } from '../format/tile_columns';

/** Rectangular planar coverage with a single material sample. */
export interface TilePlane {
    x_mm: number;
    y_mm: number;
    z_mm: number;
    width_mm: number;
    height_mm: number;
    material_index: number;
}

/**
 * Finds a rectangle whose height, normals and colour are identical to the full tile grid.
 * The last row or column may be absent at the stock boundary. Holes, slopes and mixed materials stay on the grid.
 */
export function tile_plane(column: TileColumn, heights: Float32Array, step: number): TilePlane | null {
    const z_mm = heights[0];
    if (z_mm === undefined || !Number.isFinite(z_mm)) return null;
    const width = column.width / step + 1;
    const height = column.height / step + 1;
    const spacing = column.pitch_mm * step;
    let columns = width;
    let rows = height;
    if (Number.isNaN(heights[width - 1])) columns -= 1;
    if (Number.isNaN(heights[(height - 1) * width])) rows -= 1;
    if (columns <= 1 || rows <= 1) return null;
    for (let y = 0; y < height; y += 1) {
        for (let x = 0; x < width; x += 1) {
            const value = heights[y * width + x];
            if (x < columns && y < rows ? value !== z_mm : !Number.isNaN(value)) return null;
        }
    }
    const material_index = column.material?.[0] ?? 0;
    if (column.material?.some(value => value !== material_index)) return null;
    const width_mm = (columns - 1) * spacing;
    const height_mm = (rows - 1) * spacing;
    return {
        x_mm: column.origin_x_mm + width_mm / 2, y_mm: column.origin_y_mm + height_mm / 2,
        z_mm, width_mm, height_mm, material_index,
    };
}

const CAPACITY = 256;
const MIN_DRAW_BATCH = 8;
const WHITE = new Color(0xffffff);

interface PlaneSlot {
    top: Mesh;
    plane: TilePlane;
    color: Color;
    batch: PlaneBatch;
    slot: number;
}

/** Several parts of the same stock material fit in one instanced draw. */
class PlaneBatch {
    public readonly slots: PlaneSlot[] = [];
    public readonly mesh: InstancedMesh;
    private readonly matrix = new Matrix4();

    /** Shares one planar geometry and tracks the source material's style and section clipping. */
    public constructor(private readonly root: Group, geometry: PlaneGeometry, private readonly source: MeshStandardMaterial) {
        const material = source.clone();
        material.vertexColors = false;
        this.mesh = new InstancedMesh(geometry, material, CAPACITY);
        this.mesh.name = 'flat-stock-tiles';
        this.mesh.count = 0;
        this.mesh.receiveShadow = true;
        this.mesh.frustumCulled = false;
        this.mesh.matrixAutoUpdate = false;
        this.mesh.instanceMatrix.setUsage(DynamicDrawUsage);
        this.mesh.setColorAt(0, WHITE);
        this.mesh.instanceColor?.setUsage(DynamicDrawUsage);
        this.mesh.onBeforeRender = () => {
            material.color.copy(this.source.color);
            material.clippingPlanes = this.source.clippingPlanes;
        };
    }

    /** Updates one slot's exact rectangle and colour. */
    public write(entry: PlaneSlot): void {
        const { plane, slot } = entry;
        this.matrix.makeScale(plane.width_mm, plane.height_mm, 1).setPosition(plane.x_mm, plane.y_mm, plane.z_mm);
        this.mesh.setMatrixAt(slot, this.matrix);
        this.mesh.instanceMatrix.addUpdateRange(slot * 16, 16);
        this.mesh.instanceMatrix.needsUpdate = true;
        this.mesh.setColorAt(slot, entry.color);
        this.mesh.instanceColor?.addUpdateRange(slot * 3, 3);
        if (this.mesh.instanceColor !== null) this.mesh.instanceColor.needsUpdate = true;
    }

    /** Switches to one draw once there are enough planes to justify the extra buffers. */
    public resize(): void {
        this.mesh.count = this.slots.length;
        const attached = this.mesh.parent !== null;
        if (!attached && this.mesh.count >= MIN_DRAW_BATCH) {
            this.root.add(this.mesh);
            for (const entry of this.slots) entry.top.visible = false;
        } else if (attached && this.mesh.count === 0) {
            this.mesh.removeFromParent();
        }
    }

    /** Releases instances and the private material; the shared geometry belongs to the collection. */
    public dispose(): void {
        this.mesh.removeFromParent();
        this.mesh.dispose();
        if (this.mesh.material instanceof MeshStandardMaterial) this.mesh.material.dispose();
    }
}

/** Draws unchanged planar tops in batches while keeping the original tile geometry usable for picking. */
export class TilePlaneBatch {
    private readonly slots = new Map<Mesh, PlaneSlot>();
    private readonly batches = new Map<MeshStandardMaterial, PlaneBatch[]>();
    private geometry: PlaneGeometry | null = null;

    /** Creates the draw collection under the workpiece frame. */
    public constructor(private readonly root: Group) {}

    /** Whether the viewport has enough planar tops to use compact picking geometry. */
    public get is_drawing(): boolean {
        return this.slots.size >= MIN_DRAW_BATCH;
    }

    /** Updates a top where it is planar; falls back to the grid when the tool changes that shape. */
    public set(top: Mesh, plane: TilePlane | null, color: Color = WHITE): void {
        const material = top.material;
        if (plane === null || !(material instanceof MeshStandardMaterial)) {
            this.remove(top);
            return;
        }
        let current = this.slots.get(top);
        let batches = this.batches.get(material);
        if (batches === undefined) {
            batches = [];
            this.batches.set(material, batches);
        }
        if (current !== undefined && !batches.includes(current.batch)) {
            this.remove(top);
            current = undefined;
        }
        if (current === undefined) {
            this.geometry ??= new PlaneGeometry(1, 1);
            let batch = batches.find(candidate => candidate.slots.length < CAPACITY);
            if (batch === undefined) {
                batch = new PlaneBatch(this.root, this.geometry, material);
                batches.push(batch);
            }
            current = { top, plane, color: color.clone(), batch, slot: batch.slots.length };
            this.slots.set(top, current);
            batch.slots.push(current);
            batch.write(current);
            batch.resize();
        } else if (!same_plane(current.plane, plane) || !current.color.equals(color)) {
            current.plane = plane;
            current.color.copy(color);
            current.batch.write(current);
        }
        if (current.batch.mesh.parent !== null) top.visible = false;
    }

    /** Removes a grid from its batch and fills its old slot so all rendered instances remain contiguous. */
    public remove(top: Mesh): void {
        const entry = this.slots.get(top);
        if (entry === undefined) return;
        this.slots.delete(top);
        const { batch, slot } = entry;
        const last = batch.slots.pop();
        if (last !== undefined && last !== entry) {
            batch.slots[slot] = last;
            last.slot = slot;
            batch.write(last);
        }
        batch.resize();
        top.visible = top.geometry.drawRange.count > 0;
    }

    /** Frees all batch GPU resources. */
    public dispose(): void {
        for (const batches of this.batches.values()) for (const batch of batches) batch.dispose();
        this.batches.clear();
        this.slots.clear();
        this.geometry?.dispose();
        this.geometry = null;
    }
}

/** Whether the same instance geometry can stay on the GPU. */
function same_plane(a: TilePlane, b: TilePlane): boolean {
    return a.x_mm === b.x_mm && a.y_mm === b.y_mm && a.z_mm === b.z_mm
        && a.width_mm === b.width_mm && a.height_mm === b.height_mm;
}
