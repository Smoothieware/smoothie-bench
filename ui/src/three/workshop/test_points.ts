// External
import * as THREE from 'three';

/**
 * Canvas position of a named part of the room (a rail tool is "rail:vised", the power rocker "power", the stop "estop"),
 * limited to the parts of one item when an id is given. Tests use it to aim a pointer at a thing; it is never used by the game.
 */
export function screen_of(room: THREE.Object3D, camera: THREE.Camera, canvas: HTMLCanvasElement, name: string, item_id?: string): { x: number; y: number } | null {
    let found: THREE.Object3D | null = null;
    room.traverse(part => {
        if (found !== null || part.name !== name) return;
        let owner: THREE.Object3D | null = part;
        while (item_id !== undefined && owner !== null && owner.name !== `item:${item_id}`) owner = owner.parent;
        if (item_id === undefined || owner !== null) found = part;
    });
    if (found === null) return null;
    const point = (found as THREE.Object3D).getWorldPosition(new THREE.Vector3()).project(camera);
    return { x: ((point.x + 1) / 2) * canvas.clientWidth, y: ((1 - point.y) / 2) * canvas.clientHeight };
}

/** Which item the pointer would be over at a canvas position, for tests: the first thing the ray meets (hidden hit boxes included, as in the game), or null. */
export function item_under(room: THREE.Object3D, camera: THREE.Camera, canvas: HTMLCanvasElement, x: number, y: number): string | null {
    const raycaster = new THREE.Raycaster();
    raycaster.setFromCamera(new THREE.Vector2((x / canvas.clientWidth) * 2 - 1, 1 - (y / canvas.clientHeight) * 2), camera);
    let node: THREE.Object3D | null = raycaster.intersectObjects(room.children, true).find(hit => (hit.object.parent?.name ?? "") !== "tool-rail")?.object ?? null;
    while (node !== null) {
        const id = (node.userData as { item_id?: string }).item_id;
        if (id !== undefined) return id;
        node = node.parent;
    }
    return null;
}
