// External
import * as THREE from 'three';

/**
 * Where a machine's physical control screen (the node tagged `screen:control:*`) appears on the page, through the
 * camera (dock shift included), in client pixels; null when the machine has no screen or it is off screen.
 */
export function screen_anchor(machine: THREE.Object3D | undefined, camera: THREE.Camera, canvas: HTMLCanvasElement): { x: number; y: number } | null {
    let screen: THREE.Object3D | undefined;
    machine?.traverse(node => {
        if (node.userData.tag?.startsWith?.('screen:control:')) screen = node;
    });
    if (!screen) return null;
    const point = screen.getWorldPosition(new THREE.Vector3()).project(camera);
    const box = canvas.getBoundingClientRect();
    if (Math.abs(point.x) > 1 || Math.abs(point.y) > 1 || Math.abs(point.z) > 1) return null;
    return { x: box.left + (point.x + 1) * box.width / 2, y: box.top + (1 - point.y) * box.height / 2 };
}
