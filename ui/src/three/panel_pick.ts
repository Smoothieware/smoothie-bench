// External
import type { Object3D, PerspectiveCamera, Raycaster } from 'three';

/** Keeps a picture centred in the part of a view a dock on its right leaves free, by moving it left by half the dock. */
export class ViewShift {
    private shift_px = 0;
    private size: [number, number] = [0, 0];

    public constructor(private readonly camera: () => PerspectiveCamera) {}

    /** Sets the covered width in pixels. */
    public set(shift_px: number): void {
        this.shift_px = Math.max(0, shift_px);
        this.apply(...this.size);
    }

    /** Applies the shift for a canvas of this size (call after every resize, in place of `updateProjectionMatrix`). */
    public apply(width: number, height: number): void {
        const camera = this.camera();
        this.size = [width, height];
        if (this.shift_px > 0 && width > 0) camera.setViewOffset(width, height, this.shift_px / 2, 0, width, height);
        else camera.clearViewOffset();
        camera.updateProjectionMatrix();
    }
}

/** The tag of the nearest mesh under a ray, if it names a part of a front panel (`screen:control:*` or `button:*`). */
export function panel_tag_at(raycaster: Raycaster, roots: Object3D[]): string | null {
    const tag: unknown = raycaster.intersectObjects(roots, true)[0]?.object.userData.tag;
    return typeof tag === 'string' && (tag.startsWith('screen:control:') || tag.startsWith('button:')) ? tag : null;
}
