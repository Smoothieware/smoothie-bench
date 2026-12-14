// External
import * as THREE from 'three';

/**
 * Screen position (in canvas pixels) of an item's group. With `size_mm` the point is the far top edge (past an open lid), so hover
 * controls never cover a screen or a bed that is to be clicked.
 */
export function item_screen_position(group: THREE.Object3D, size_mm: readonly [number, number, number] | undefined, is_lid_open: boolean, camera: THREE.Camera, canvas: HTMLCanvasElement): { x: number; y: number } {
    const up_mm = (size_mm?.[2] ?? 0) / 2 + (is_lid_open ? size_mm?.[1] ?? 0 : 0);
    const point = group.position.clone().add(new THREE.Vector3(0, up_mm / 1000, -(size_mm?.[1] ?? 0) / 2000)).project(camera);
    return { x: ((point.x + 1) / 2) * canvas.clientWidth, y: ((1 - point.y) / 2) * canvas.clientHeight };
}
