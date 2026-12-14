// External
import * as THREE from 'three';

// Ours
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { DRAWER_SIDE_M, drawer_rows, drawer_travel_m } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';

/** Which drawer of a bench is out and how far (0 closed .. 1 fully out); `drawer` is -1 when all are shut. */
export interface DrawerPose { drawer: number; extent: number }

/** Every drawer shut. */
export const SHUT_DRAWERS: DrawerPose = { drawer: -1, extent: 0 };

const MM = 0.001;
/** Panel thickness of a drawer front or door, metres. */
const FRONT_M = 0.02;
const GAP_M = 0.005;

const STEEL = { color: 0x6d7886, roughness: 0.6, metalness: 0.15 } as const;
const FRONT = { color: 0x8794a3, roughness: 0.55, metalness: 0.1 } as const;
const HANDLE = { color: 0xe4e8ec, roughness: 0.35, metalness: 0.6 } as const;
const INSIDE = { color: 0x4a525c, roughness: 0.85 } as const;

function panel(size: [number, number, number], at: [number, number, number], style: THREE.MeshStandardMaterialParameters, name = ''): THREE.Mesh {
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(...size), new THREE.MeshStandardMaterial(style));
    mesh.position.set(...at);
    mesh.name = name;
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    return mesh;
}

/** The sliding part of one drawer: a full-width front, handle, and (when it is the one pulled out) its floor and walls. */
function drawer_box(frame: BenchFrame, index: number, is_out: boolean): THREE.Group {
    const box = new THREE.Group();
    box.name = `drawerbox:${index}`;
    const name = `drawer:${index}`;
    const rows = drawer_rows(frame)[index] ?? { top: frame.height, bottom: frame.height - 0.1 };
    const slot = rows.top - rows.bottom;
    const centre_y = (rows.top + rows.bottom) / 2;
    const inner = frame.drawer_inner_mm[index] ?? { x: 600, y: 450, z: 120 };
    const travel = drawer_travel_m(frame, index);
    const front_z = frame.depth / 2 + travel + FRONT_M / 2;
    const front = panel([frame.width - GAP_M * 2, slot - GAP_M * 2, FRONT_M], [frame.left_x + frame.width / 2, centre_y, front_z], FRONT, name);
    front.userData.is_front = true;
    const handle = panel([Math.min(0.3, frame.width * 0.25), 0.016, 0.018], [front.position.x, centre_y + Math.min(slot * 0.2, 0.03), front_z + FRONT_M / 2 + 0.008], HANDLE, name);
    handle.userData.is_front = true;
    box.add(front, handle);
    if (is_out) {
        const floor_top = rows.bottom + 0.01;
        const wall_height = Math.min(inner.z * MM, slot - 0.03);
        const width = frame.width - 2 * DRAWER_SIDE_M;
        const middle = frame.left_x + frame.width / 2;
        const z = frame.depth / 2 + travel / 2;
        box.add(panel([width + 0.024, 0.012, travel], [middle, floor_top - 0.006, z], INSIDE, name));
        for (const side of [-1, 1]) box.add(panel([0.012, wall_height, travel], [middle + side * (width / 2 + 0.006), floor_top + wall_height / 2 - 0.006, z], FRONT, name));
    }
    return box;
}

/** Puts a drawer box at how far out it is (its parts are built fully out; shut, they hide inside the cabinet body). */
export function slide_drawer_box(box: THREE.Object3D, frame: BenchFrame, index: number, extent: number): void {
    box.position.z = (extent - 1) * drawer_travel_m(frame, index);
}

/**
 * The closed cabinet under a bench top: a solid body with no open sides and drawer fronts across its whole width (thin ones up high, taller
 * ones low down); a bench without drawers gets doors instead. Only the drawer in `pose` shows a floor and walls.
 */
export function build_cabinet(frame: BenchFrame, pose: DrawerPose, parent: THREE.Group): void {
    const height = frame.height - WORKSHOP_TUNING.top_thickness_m;
    parent.add(panel([frame.width, height, frame.depth], [frame.left_x + frame.width / 2, height / 2, 0], STEEL, 'cabinet'));
    if (frame.drawer_count === 0) {
        const front_z = frame.depth / 2 + FRONT_M / 2;
        const count = Math.max(1, Math.round(frame.width / 0.45));
        for (let index = 0; index < count; index += 1) {
            const width = frame.width / count;
            const left = frame.left_x + width * index;
            parent.add(panel([width - GAP_M * 2, height - 0.03 - GAP_M * 2, FRONT_M], [left + width / 2, (height + 0.03) / 2, front_z], FRONT, 'door'));
            parent.add(panel([0.016, Math.min(0.2, height * 0.3), 0.018], [left + width - 0.05, (height + 0.03) / 2, front_z + FRONT_M / 2 + 0.008], HANDLE, 'door'));
        }
    }
    for (let index = 0; index < frame.drawer_count; index += 1) {
        const box = drawer_box(frame, index, index === pose.drawer);
        slide_drawer_box(box, frame, index, index === pose.drawer ? pose.extent : 0);
        parent.add(box);
    }
}
