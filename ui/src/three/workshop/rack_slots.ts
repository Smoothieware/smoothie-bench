// External
import * as THREE from 'three';

/** Fallback for station markers without modelled jaws. */
const MARKER_RADIUS_M = 0.008;

/** The rack slot markers of a machine model, in slot order. */
function slot_marks(machine: THREE.Object3D): THREE.Object3D[] {
    const marks: THREE.Object3D[] = [];
    machine.traverse(node => { if (node.name.startsWith('slot:')) marks.push(node); });
    return marks;
}

/** Intersect the gap between the two inner jaw faces in the carrier's own frame. */
function opening_hit(mark: THREE.Object3D, ray: THREE.Ray): THREE.Vector3 | null {
    const parent = mark.parent;
    if (!parent) return null;
    let left: THREE.Box3 | undefined, right: THREE.Box3 | undefined;
    let has_jaws = false;
    for (const jaw of parent.children) {
        if (jaw.name !== 'drawbar_fork' || !(jaw instanceof THREE.Mesh)) continue;
        has_jaws = true;
        const geometry: THREE.BufferGeometry = jaw.geometry;
        if (!geometry.boundingBox) geometry.computeBoundingBox();
        const box = geometry.boundingBox?.clone().applyMatrix4(jaw.matrix);
        if (!box || box.min.y > mark.position.y || box.max.y < mark.position.y) continue;
        if (box.max.x < mark.position.x && (!left || left.max.x < box.max.x)) left = box;
        if (box.min.x > mark.position.x && (!right || right.min.x > box.min.x)) right = box;
    }
    if (!has_jaws) {
        const centre = mark.getWorldPosition(new THREE.Vector3());
        return ray.intersectSphere(new THREE.Sphere(centre, MARKER_RADIUS_M), new THREE.Vector3());
    }
    if (!left || !right) return null;
    const gap = new THREE.Box3(left.min.clone().max(right.min), left.max.clone().min(right.max));
    gap.min.x = left.max.x;
    gap.max.x = right.min.x;
    if (gap.isEmpty()) return null;
    const local = ray.clone().applyMatrix4(parent.matrixWorld.clone().invert());
    const hit = local.intersectBox(gap, new THREE.Vector3());
    return hit?.applyMatrix4(parent.matrixWorld) ?? null;
}

/** Return the first opening along the ray, numbered in definition order. */
export function slot_under(machine: THREE.Object3D, ray: THREE.Ray): number | null {
    machine.updateWorldMatrix(true, true);
    let best: number | null = null, nearest = Infinity;
    slot_marks(machine).forEach((mark, index) => {
        const hit = opening_hit(mark, ray);
        if (!hit) return;
        const distance = ray.origin.distanceToSquared(hit);
        if (distance < nearest) { nearest = distance; best = index + 1; }
    });
    return best;
}

/** World position of slot `n`, or null when the model is not drawn yet. */
export function slot_world(machine: THREE.Object3D, n: number): THREE.Vector3 | null {
    return slot_marks(machine)[n - 1]?.getWorldPosition(new THREE.Vector3()) ?? null;
}
