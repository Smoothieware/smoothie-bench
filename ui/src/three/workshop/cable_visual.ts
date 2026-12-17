import * as THREE from 'three';

import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { coil_along, settle_rope } from './cable_rope';
import type { RopePoint } from './cable_rope';
import { dispose_visual } from './item_visual';
import type { CableLink } from '../../workshop/links';

/** A pendant's cable: a coiled dark tube hanging between the pendant and its machine. */
export function cable_visual(from: THREE.Object3D, to: THREE.Object3D): THREE.Mesh {
    // It plugs into the machine's case: the point of its bounding box nearest the pendant, just above the bench.
    const box = new THREE.Box3().setFromObject(to);
    const socket = box.clampPoint(from.position, new THREE.Vector3());
    socket.y = Math.min(box.max.y, box.min.y + 0.04);
    const span = from.position.distanceTo(socket);
    // The cable is as long as the gap plus some slack, never longer than the cable the pendant comes with, and rests on the lower end's surface.
    const length = Math.min(WORKSHOP_TUNING.cable_length_m, span * 1.25 + 0.3);
    const points = rope_points(from.position, socket, length);
    const curve = new THREE.CatmullRomCurve3(points.map(point => new THREE.Vector3(point.x, point.y, point.z)));
    return new THREE.Mesh(new THREE.TubeGeometry(curve, points.length, 0.003, 5, false), new THREE.MeshStandardMaterial({ color: 0x15171b, roughness: 0.8 }));
}

/** Settled, coiled ropes by their ends and length: a rebuild with nothing moved does not run the rope physics again. */
const ROPES = new Map<string, RopePoint[]>();
const ROPE_CACHE_SIZE = 64;

/** The coiled rope between two ends, from the cache when the same ends and length were settled before (least recently used goes first). */
function rope_points(from: THREE.Vector3, socket: THREE.Vector3, length: number): RopePoint[] {
    const key = [from.x, from.y, from.z, socket.x, socket.y, socket.z, length].map(value => Math.round(value * 1e5)).join(',');
    let points = ROPES.get(key);
    if (points === undefined) {
        points = coil_along(settle_rope(from, socket, length, Math.min(from.y, socket.y)));
        if (ROPES.size >= ROPE_CACHE_SIZE) ROPES.delete(ROPES.keys().next().value!);
    } else ROPES.delete(key);
    ROPES.set(key, points);
    return points;
}

/** Draws the cables between where their ends are now, replacing the ones in the room. */
export function lay_cables(room: THREE.Group, meshes: ReadonlyMap<string, THREE.Object3D>, cables: readonly CableLink[]): void {
    for (const child of [...room.children]) {
        if (!child.name.startsWith('cable:')) continue;
        room.remove(child);
        dispose_visual(child);
    }
    for (const cable of cables) {
        const from = meshes.get(cable.pendant_id);
        const to = meshes.get(cable.machine_id);
        if (from === undefined || to === undefined) continue;
        const tube = cable_visual(from, to);
        tube.name = `cable:${cable.pendant_id}`;
        room.add(tube);
    }
}
