// External
import * as THREE from 'three';

// Ours
import { room_span } from './room_shell';
import type { BenchFrame } from './workshop_layout';

const MM = 0.001;

interface EquipmentPlacement {
    equipment: THREE.Group;
    group: THREE.Group;
    frames: readonly BenchFrame[];
    size: readonly [number, number, number];
    occupied: THREE.Box3[];
    room: THREE.Object3D;
}

/** Hang the backer just outside the operator's sightline to the machine.
 * Use the pegboard face where present and the brick wall behind stands. */
export function mount_equipment({ equipment, group, frames, size, occupied, room }: EquipmentPlacement): void {
    const span = room_span(Math.min(...frames.map(f => f.left_x)), Math.max(...frames.map(f => f.left_x + f.width)),
        Math.max(...frames.map(f => f.depth)));
    const backer = equipment.children.find(part => part.userData.tag === 'wall');
    if (!backer) return;
    // A previous hanger may have left metre-scaled world matrices on this
    // detached link. Measure the primitive in machine-local millimetres.
    if (!(backer instanceof THREE.Mesh)) return;
    if (backer.matrixAutoUpdate) backer.updateMatrix();
    backer.geometry.computeBoundingBox();
    const board = new THREE.Box3().copy(backer.geometry.boundingBox).applyMatrix4(backer.matrix);
    const centre = board.getCenter(new THREE.Vector3());
    const half = (board.max.x - board.min.x) * MM / 2;
    const width = Math.abs(Math.cos(group.rotation.y)) * size[0] + Math.abs(Math.sin(group.rotation.y)) * size[1];
    const distance = width * MM / 2 + half + 0.06;
    const owner = frames.find(f => group.position.x >= f.left_x && group.position.x <= f.left_x + f.width);
    const preferred = centre.x < 0 ? -1 : 1;
    const sides = [preferred, -preferred];
    if (owner) {
        const spare = (side: number): number => side > 0
            ? owner.left_x + owner.width - group.position.x : group.position.x - owner.left_x;
        if (spare(preferred) < distance + half && spare(-preferred) > spare(preferred)) sides.reverse();
    }
    // The stand camera aims at table height. Keep a tall mill's panel in
    // the frame even when its head extends above the initial view.
    const height = size[2] > 2000 ? 1.23 : 1.55;
    for (const y of [height, height-0.24, height+0.24, 2.01, 2.47, 2.93]) {
        for (const side of sides) {
            let x = group.position.x + side * distance;
            if (owner?.wall_columns && owner.width > 2 * half) {
                x = THREE.MathUtils.clamp(x, owner.left_x + half, owner.left_x + owner.width - half);
                if (Math.abs(x - group.position.x) < distance - 0.06 && y < group.position.y + size[2] * MM / 2 + 0.22) continue;
            }
            const area = new THREE.Box3(new THREE.Vector3(x-half-0.02, y-0.2, -1), new THREE.Vector3(x+half+0.02, y+0.2, 1));
            if (area.min.x < span.left || area.max.x > span.right || occupied.some(box => box.intersectsBox(area))) continue;
            const bench = frames.find(f => f.wall_columns && x >= f.left_x && x <= f.left_x + f.width);
            const z = bench ? -bench.depth / 2 + 0.01 : span.back;
            const hanger = new THREE.Group();
            hanger.name = 'wall:' + group.name;
            hanger.scale.setScalar(MM);
            hanger.rotation.x = -Math.PI / 2;
            hanger.position.set(x - centre.x * MM, y - centre.z * MM, z + board.max.y * MM + 0.001);
            hanger.add(equipment);
            room.add(hanger);
            occupied.push(area);
            return;
        }
    }
}
