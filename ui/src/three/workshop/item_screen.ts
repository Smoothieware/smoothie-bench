// External
import * as THREE from 'three';

// Ours
import { solid_box } from './turn_gizmo';

/**
 * Screen position (in canvas pixels) of an item's group. With `size_mm` the point is the far top edge (past an open lid), so hover
 * controls never cover a screen or a bed that is to be clicked.
 */
export function item_screen_position(group: THREE.Object3D, size_mm: readonly [number, number, number] | undefined, is_lid_open: boolean, camera: THREE.Camera, canvas: HTMLCanvasElement): { x: number; y: number } {
    const up_mm = (size_mm?.[2] ?? 0) / 2 + (is_lid_open ? size_mm?.[1] ?? 0 : 0);
    const point = group.position.clone().add(new THREE.Vector3(0, up_mm / 1000, -(size_mm?.[1] ?? 0) / 2000)).project(camera);
    return { x: ((point.x + 1) / 2) * canvas.clientWidth, y: ((1 - point.y) / 2) * canvas.clientHeight };
}

/** Diagnostic names of the first few objects under a point on the room canvas. */
export function hit_chain(view: { canvas: HTMLCanvasElement; room: THREE.Group; eye: { camera: THREE.Camera } }, x: number, y: number): string[] {
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2((x / view.canvas.clientWidth) * 2 - 1, 1 - (y / view.canvas.clientHeight) * 2), view.eye.camera);
    return ray.intersectObjects(view.room.children, true).slice(0, 4).map(hit => {
        const chain: string[] = [];
        let node: THREE.Object3D | null = hit.object;
        while (node !== null && chain.length < 6) { chain.push(node.name); node = node.parent; }
        return chain.join('<');
    });
}

/** Project the solid geometry, excluding selection markers and labels. */
export function item_screen_box({ group, camera, canvas }: {
    group: THREE.Group | undefined; camera: THREE.Camera; canvas: HTMLCanvasElement;
}): { x: number; top: number; bottom: number } | null {
    if (group === undefined) return null;
    const box = solid_box(group);
    if (box.isEmpty()) return null;
    const corners = [box.min.x, box.max.x].flatMap(x => [box.min.y, box.max.y].flatMap(y => [box.min.z, box.max.z].map(z => new THREE.Vector3(x, y, z).project(camera))));
    const [width, height] = [canvas.clientWidth, canvas.clientHeight];
    const ys = corners.map(point => ((1 - point.y) / 2) * height);
    const xs = corners.map(point => ((point.x + 1) / 2) * width);
    return { x: (Math.min(...xs) + Math.max(...xs)) / 2, top: Math.min(...ys), bottom: Math.max(...ys) };
}
