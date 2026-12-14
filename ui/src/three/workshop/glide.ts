/** Things that changed place since the last rebuild travel there instead of jumping. */
import type * as THREE from 'three';

const EASE = 0.28;
const NEAR_M = 0.002;

export class Glide {
    private readonly moving = new Map<THREE.Object3D, THREE.Vector3>();

    /** Where each thing is now, taken before the room is rebuilt. */
    public remember(meshes: ReadonlyMap<string, THREE.Object3D>): Map<string, THREE.Vector3> {
        return new Map([...meshes].map(([id, group]) => [id, group.position.clone()]));
    }

    /** Sends each rebuilt thing back to where it was and lets it travel to where it now belongs. */
    public start(meshes: ReadonlyMap<string, THREE.Object3D>, before: ReadonlyMap<string, THREE.Vector3>, is_instant: boolean): void {
        this.moving.clear();
        if (is_instant) return;
        for (const [id, group] of meshes) {
            const from = before.get(id);
            if (from === undefined || from.distanceTo(group.position) < NEAR_M) continue;
            this.moving.set(group, group.position.clone());
            group.position.copy(from);
        }
    }

    /** A thing taken in the hand stops travelling. */
    public stop(group: THREE.Object3D): void { this.moving.delete(group); }

    /** One frame; true while anything still travels. */
    public step(): boolean {
        for (const [group, to] of this.moving) {
            group.position.lerp(to, EASE);
            if (group.position.distanceTo(to) >= NEAR_M) continue;
            group.position.copy(to);
            this.moving.delete(group);
        }
        return this.moving.size > 0;
    }
}
