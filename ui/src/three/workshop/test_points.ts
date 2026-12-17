// External
import * as THREE from 'three';
import { vertices_of } from './machine_view';

/**
 * Canvas position of a named part of the room (a rail tool is "rail:vised", the power rocker "power", the stop "estop"),
 * limited to the parts of one item when an id is given. Tests use it to aim a pointer at a thing; it is never used by the game.
 */
export function screen_of(room: THREE.Object3D, camera: THREE.Camera, canvas: HTMLCanvasElement, name: string, item_id?: string): { x: number; y: number } | null {
    let found: THREE.Object3D | null = null;
    room.traverse(part => {
        // A hidden part (a generic operator box under a model's own front panel) cannot be clicked: aim at the visible thing, which may be a panel button of that name.
        if (found !== null || (part.name !== name && (part.userData as { tag?: unknown }).tag !== `button:${name}`) || !is_shown(part)) return;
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

function is_shown(part: THREE.Object3D): boolean {
    for (let at: THREE.Object3D | null = part; at !== null; at = at.parent) if (!at.visible) return false;
    return true;
}

/** Report actual projected machine bounds and render state to the development room harness. */
export function camera_sample(scene: import('./WorkshopScene').WorkshopScene) {
    const { eye, canvas, stage, navigation, view } = scene;
    const group = view ? scene.room.getObjectByName('item:' + view.item_id) : undefined;
    const width = canvas.clientWidth, height = canvas.clientHeight;
    const free = width - eye.covered_px;
    const pixels = group ? vertices_of(group).map(point => point.project(eye.camera)) : [];
    const extents = new THREE.Box3().setFromPoints(pixels);
    const x = (extents.min.x + 1) * width / 2, y = (1 - extents.max.y) * height / 2;
    const right = free - (extents.max.x + 1) * width / 2, bottom = (1 + extents.min.y) * height / 2;
    const sample = navigation.tracking.read(view?.item_id ?? '');
    const tip = typeof sample === 'string' ? null : sample.position().project(eye.camera);
    const target = new THREE.Vector3().copy(eye.displayed().target);
    const radius = eye.camera.position.distanceTo(target);
    const gl = canvas.getContext('webgl2');
    const info = gl?.getExtension('WEBGL_debug_renderer_info');
    return { item: view?.item_id, mode: navigation.mode, serial: navigation.serial, ready: view && scene.models.has(view.item_id),
        tip: tip && [(tip.x + 1) * width / 2, (1 - tip.y) * height / 2, tip.z],
        ghosts: stage.ghost_count, field_mm: 2000 * radius * Math.tan(eye.camera.fov * Math.PI / 360),
        local: target.applyMatrix4(stage.root.clone().invert()).toArray(),
        direction: eye.camera.position.clone().applyMatrix4(stage.root.clone().invert()).sub(target).normalize().toArray(),
        margins: pixels.length ? [x, right, y, bottom] : [], ratio: eye.zoom(), free, height,
        eye: eye.camera.position.toArray(), target: eye.displayed().target, near: eye.camera.near, far: eye.camera.far,
        hidden: stage.obstructions.hidden.size, faded: stage.obstructions.faded.size, targets: stage.targets.length,
        gpu: gl && info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : null };
}
