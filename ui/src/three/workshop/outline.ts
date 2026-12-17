// External
import * as THREE from 'three';

/** Bar thickness in metres, normally and with the high-contrast setting. */
const THIN_M = 0.002;
const THICK_M = 0.007;

/** Twelve bars along the edges of an item's box, so hover and selection read without relying on a label. */
export function build_outline(target: THREE.Object3D, is_high_contrast: boolean, hover = false): THREE.Group {
    const box = new THREE.Box3().setFromObject(target).expandByScalar(0.006);
    const size = box.getSize(new THREE.Vector3());
    const centre = box.getCenter(new THREE.Vector3());
    const thickness = (is_high_contrast ? THICK_M : THIN_M) * (hover ? 0.65 : 1.6);
    const material = new THREE.MeshBasicMaterial({ color: is_high_contrast ? 0xffee00 : hover ? 0xffe6a8 : 0x7fb4ff, depthTest: !is_high_contrast });
    const group = new THREE.Group();
    group.name = 'outline';
    for (let axis = 0; axis < 3; axis += 1) {
        const lengths = [thickness, thickness, thickness];
        lengths[axis] = size.getComponent(axis) + thickness;
        for (const first of [-0.5, 0.5]) {
            for (const second of [-0.5, 0.5]) {
                const bar = new THREE.Mesh(new THREE.BoxGeometry(lengths[0], lengths[1], lengths[2]), material);
                const at = centre.clone();
                const [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
                at.setComponent(u, at.getComponent(u) + first * size.getComponent(u));
                at.setComponent(v, at.getComponent(v) + second * size.getComponent(v));
                bar.position.copy(at);
                bar.raycast = () => {};
                bar.renderOrder = 4;
                group.add(bar);
            }
        }
    }
    return group;
}
