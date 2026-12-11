// External
import * as THREE from 'three';

/** Machines are open frames: a ray through the middle of one hits no part, so their enclosing boxes count too. */
export class OpenFrames {
    private readonly boxes = new Map<string, THREE.Box3>();

    /** Forgets every box, before the room is rebuilt. */
    public clear(): void { this.boxes.clear(); }

    /** Remembers the box of one machine as it stands now. */
    public add(item_id: string, group: THREE.Object3D, body: THREE.Object3D): void {
        group.updateWorldMatrix(true, true);
        this.boxes.set(item_id, new THREE.Box3().setFromObject(body));
    }

    /** The machine a dragged item would be fitted to: under the pointer, not itself, and only for items that fit one. */
    public mount_under(ray: THREE.Ray, held_id: string, is_fittable: boolean): string | null {
        return is_fittable ? this.pick(ray, held_id) : null;
    }

    /** The nearest machine whose box the ray crosses. */
    public pick(ray: THREE.Ray, except_id?: string): string | null {
        let best: { id: string; distance: number } | null = null;
        const at = new THREE.Vector3();
        for (const [id, box] of this.boxes) {
            if (id === except_id || ray.intersectBox(box, at) === null) continue;
            const distance = at.distanceTo(ray.origin);
            if (best === null || distance < best.distance) best = { id, distance };
        }
        return best?.id ?? null;
    }
}
