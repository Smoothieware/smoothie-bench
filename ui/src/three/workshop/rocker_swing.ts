// External
import * as THREE from 'three';

/** Rocker tilt when on, radians; off is the negative. */
export const ROCKER_TILT = 0.3;
/** Time of a full swing from one stop to the other, ms. */
export const SWING_MS = 100;

/** One step towards the target angle at a constant speed; returns the new angle. Reduced motion jumps. */
export function swing_angle(current: number, target: number, dt_ms: number, is_reduced: boolean): number {
    if (is_reduced) return target;
    const reach = (2 * ROCKER_TILT * Math.max(0, dt_ms)) / SWING_MS;
    return Math.abs(target - current) <= reach ? target : current + Math.sign(target - current) * reach;
}

/** The rocker of a power switch: the moving mesh sits in front of its housing. */
export function rocker_of(root: THREE.Object3D): THREE.Mesh | null {
    let found: THREE.Mesh | null = null;
    root.traverse(node => {
        if (found === null && node instanceof THREE.Mesh && node.name === 'power' && node.position.z > 0.01) found = node;
    });
    return found;
}

/**
 * Tips a rocker towards the opposite state while its switch waits for the board and back to where it was when the wait
 * ends without the machine changing state (a refusal). A rebuilt panel starts at the real state, so nothing is flipped.
 */
export function set_rocker_pending(root: THREE.Object3D | undefined, is_pending: boolean): void {
    const mesh = root === undefined ? null : rocker_of(root);
    if (mesh === null) return;
    const home = mesh.userData.rocker_home as number | undefined ?? mesh.rotation.x;
    mesh.userData.rocker_home = home;
    mesh.userData.rocker_target = is_pending ? -home : home;
}

/** Shows a power switch waiting for the board: the rocker tips and its housing (bezel) glows amber, both undone when the wait ends. */
export function show_power_pending(root: THREE.Object3D | undefined, is_pending: boolean): void {
    set_rocker_pending(root, is_pending);
    root?.traverse(node => {
        if (!(node instanceof THREE.Mesh) || node.name !== 'power' || !(node.material instanceof THREE.MeshStandardMaterial)) return;
        if (node.geometry.type !== 'BoxGeometry' || node.position.z > 0.01) return; // The housing, not the rocker itself.
        node.material.emissive.setHex(is_pending ? 0xf0b429 : 0x000000);
        node.material.emissiveIntensity = is_pending ? 0.9 : 0;
    });
}

/** Per frame: moves every tipped rocker one step. True while any is still moving. */
export function step_rockers(roots: Iterable<THREE.Object3D>, dt_ms: number, is_reduced: boolean): boolean {
    let is_moving = false;
    for (const root of roots) {
        const mesh = rocker_of(root);
        const target = mesh?.userData.rocker_target as number | undefined;
        if (mesh === null || target === undefined || mesh.rotation.x === target) continue;
        mesh.rotation.x = swing_angle(mesh.rotation.x, target, dt_ms, is_reduced);
        is_moving = true;
    }
    return is_moving;
}
