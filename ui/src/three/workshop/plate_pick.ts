// External
import * as THREE from 'three';

/** The bench whose name plate is the first thing the ray meets, if any (anything hung in front of it hides it). */
export function plate_slot_under(raycaster: THREE.Raycaster, room: THREE.Object3D): string | null {
    const slot = raycaster.intersectObjects(room.children, true)[0]?.object.userData['plate_slot'];
    return typeof slot === 'string' ? slot : null;
}

/** Canvas position of a bench's name plate, for tests; null when the room has no such plate. */
export function plate_screen(room: THREE.Object3D, camera: THREE.Camera, canvas: HTMLCanvasElement, slot_id: string): { x: number; y: number } | null {
    let found: THREE.Object3D | null = null;
    room.traverse(part => { if (found === null && part.userData['plate_slot'] === slot_id) found = part; });
    if (found === null) return null;
    const point = (found as THREE.Object3D).getWorldPosition(new THREE.Vector3()).project(camera);
    return { x: ((point.x + 1) / 2) * canvas.clientWidth, y: ((1 - point.y) / 2) * canvas.clientHeight };
}
