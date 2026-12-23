/** Things that changed place since the last rebuild travel there instead of jumping. */
import type * as THREE from 'three';

const RETURN_MS = 140;
const NEAR_M = 0.002;

export class Glide {
    private started = 0;
    private readonly moving = new Map<THREE.Object3D, { from: THREE.Vector3; to: THREE.Vector3 }>();

    /** Where each thing is now, taken before the room is rebuilt. */
    public remember(meshes: ReadonlyMap<string, THREE.Object3D>): Map<string, THREE.Vector3> {
        return new Map([...meshes].map(([id, group]) => [id, group.position.clone()]));
    }

    /** Sends each rebuilt thing back to where it was and lets it travel to where it now belongs. */
    public start(meshes: ReadonlyMap<string, THREE.Object3D>, before: ReadonlyMap<string, THREE.Vector3>, is_instant: boolean): void {
        this.started = performance.now();
        this.moving.clear();
        if (is_instant) return;
        for (const [id, group] of meshes) {
            // The tray restores its own pose asynchronously. A glide must not overwrite it.
            if (group.userData.tray_for) continue;
            const from = before.get(id);
            if (from === undefined || from.distanceTo(group.position) < NEAR_M) continue;
            this.moving.set(group, { from, to: group.position.clone() });
            group.position.copy(from);
        }
    }

    /** A thing taken in the hand stops travelling. */
    public stop(group: THREE.Object3D): void { this.moving.delete(group); }

    /** One frame; true while anything still travels. */
    public step(): boolean {
        const fraction = Math.min(1, (performance.now() - this.started) / RETURN_MS);
        for (const [group, { from, to }] of this.moving) {
            group.position.lerpVectors(from, to, 1 - (1 - fraction) ** 3);
            if (fraction < 1) continue;
            group.position.copy(to);
            this.moving.delete(group);
        }
        return this.moving.size > 0;
    }
}
