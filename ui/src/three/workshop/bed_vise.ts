import * as THREE from 'three';
import { box, cyl, mat, rbox } from './models/kit';

/** Direct-to-table workholding has no riser in the simulation. Its two jaw blocks
 * bolt to the slots on either side of the stock. The moving jaw has a horizontal screw. */
export function bed_vise(size: readonly [number, number, number]): THREE.Group {
    const group = new THREE.Group();
    group.name = 'bed_vise';
    const width = size[0] / 1000, depth = Math.min(0.1, size[1] / 1000);
    const height = Math.min(0.025, size[2] * 0.0007);
    const floor = -size[2] / 2000;
    for (const sign of [-1, 1]) {
        const jaw = new THREE.Group();
        jaw.position.set(sign * width / 2, floor, 0);
        jaw.rotation.y = sign < 0 ? Math.PI : 0;
        group.add(jaw);
        const block = new THREE.Mesh(rbox(0.033, height, depth, 0.001), mat('#255987'));
        block.position.set(0.0225, height / 2, 0);
        const contact = new THREE.Mesh(box(0.006, height, depth), mat('steel'));
        contact.position.set(0.003, height / 2, 0);
        jaw.add(block, contact);
        for (const end of [-1, 1]) {
            const bolt = new THREE.Mesh(cyl(0.005, 0.005, 0.002, 6), mat('black_oxide'));
            bolt.position.set(0.024, height + 0.001, end * depth * 0.34);
            jaw.add(bolt);
        }
        if (sign > 0) {
            const screw = new THREE.Mesh(cyl(0.004, 0.004, 0.019, 24), mat('steel'));
            screw.rotation.z = Math.PI / 2;
            screw.position.set(0.048, height / 2, 0);
            jaw.add(screw);
            const hub = new THREE.Mesh(cyl(0.006, 0.006, 0.009, 6), mat('black_oxide'));
            hub.rotation.z = Math.PI / 2;
            hub.position.set(0.06, height / 2, 0);
            jaw.add(hub);
        }
    }
    return group;
}
