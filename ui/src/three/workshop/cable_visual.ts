import * as THREE from 'three';

import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { coil_along, settle_rope } from './cable_rope';

/** A pendant's cable: a coiled dark tube hanging between the pendant and its machine. */
export function cable_visual(from: THREE.Object3D, to: THREE.Object3D): THREE.Mesh {
    // It plugs into the machine's case: the point of its bounding box nearest the pendant, just above the bench.
    const box = new THREE.Box3().setFromObject(to);
    const socket = box.clampPoint(from.position, new THREE.Vector3());
    socket.y = Math.min(box.max.y, box.min.y + 0.04);
    const span = from.position.distanceTo(socket);
    // The cable is as long as the gap plus some slack, never longer than the cable the pendant comes with, and rests on the lower end's surface.
    const length = Math.min(WORKSHOP_TUNING.cable_length_m, span * 1.25 + 0.3);
    const points = coil_along(settle_rope(from.position, socket, length, Math.min(from.position.y, socket.y)));
    const curve = new THREE.CatmullRomCurve3(points.map(point => new THREE.Vector3(point.x, point.y, point.z)));
    return new THREE.Mesh(new THREE.TubeGeometry(curve, points.length, 0.003, 5, false), new THREE.MeshStandardMaterial({ color: 0x15171b, roughness: 0.8 }));
}
