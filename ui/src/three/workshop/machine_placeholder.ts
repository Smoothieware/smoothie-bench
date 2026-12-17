// External
import * as THREE from 'three';

const MM = 0.001;

/**
 * What a machine item shows until its own definition has been fetched: a faint outline of its size box. It is named
 * `visual:machine` so `MachineModels.dress` swaps it for the real model. It draws no machine design on purpose: a
 * stylised stand-in showed a different machine for a moment and then jumped to the real one.
 *
 * @param size_mm Footprint width and depth, then height, in millimetres.
 * @returns The placeholder group, centred on its size box with +y up.
 */
export function build_machine_placeholder(size_mm: readonly [number, number, number]): THREE.Group {
    const box = new THREE.BoxGeometry(size_mm[0] * MM, size_mm[2] * MM, size_mm[1] * MM);
    const group = new THREE.Group();
    group.name = 'visual:machine';
    const body = new THREE.Mesh(box, new THREE.MeshBasicMaterial({ color: 0x8fa3b8, transparent: true, opacity: 0.12, depthWrite: false }));
    body.name = 'body';
    const outline = new THREE.LineSegments(new THREE.EdgesGeometry(box), new THREE.LineBasicMaterial({ color: 0x8fa3b8, transparent: true, opacity: 0.55 }));
    outline.name = 'outline_lines';
    group.add(body, outline);
    return group;
}
