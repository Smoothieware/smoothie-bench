// External
import { Matrix4, Plane, Vector3 } from 'three';

/**
 * The one cut a workpiece view may show: the layer view (material above a height hidden) or the section gauge
 * (material on one side of an axis plane hidden). Both are kept in the view's local frame and moved into the
 * world each frame, so the cut follows a moving table.
 */
export class ViewClip {
    /** Layer view height, local Z (`null`: off). */
    public height_mm: number | null = null;
    private section: Plane | null = null;
    /** The world plane given to the materials. */
    public readonly world: Plane = new Plane(new Vector3(0, 0, -1), 0);

    public get is_on(): boolean { return this.height_mm !== null || this.section !== null; }

    /** The materials' clipping planes. */
    public planes(): Plane[] { return this.is_on ? [this.world] : []; }

    public set_height(height_mm: number | null): void {
        this.height_mm = height_mm !== null && Number.isFinite(height_mm) ? height_mm : null;
        this.section = null;
    }

    /** Keeps the positive side of `axis` at `local_mm` when `keep_positive`, otherwise the negative side. */
    public set_section(section: { axis: 0 | 1 | 2; local_mm: number; keep_positive: boolean } | null): void {
        this.height_mm = null;
        if (section === null || !Number.isFinite(section.local_mm)) { this.section = null; return; }
        const normal = new Vector3().setComponent(section.axis, section.keep_positive ? 1 : -1);
        this.section = new Plane(normal, section.keep_positive ? -section.local_mm : section.local_mm);
    }

    /** Whether a local point is on the hidden side. */
    public hides(point: Vector3): boolean {
        if (this.height_mm !== null) return point.z > this.height_mm;
        return this.section !== null && this.section.distanceToPoint(point) < 0;
    }

    /** Moves the world plane to the view's current pose. */
    public update(matrix_world: Matrix4): void {
        if (this.section) this.world.copy(this.section).applyMatrix4(matrix_world);
        else if (this.height_mm !== null) this.world.set(new Vector3(0, 0, -1), this.height_mm).applyMatrix4(matrix_world);
    }
}
