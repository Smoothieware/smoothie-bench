// External
import * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { fit_distance } from './camera_levels';
import type { CameraPose } from './camera_levels';
import { bed_half_mm } from './work_area';

const MM = 0.001;
/** How high the camera looks down on a machine at first: more from the front than from above. */
export const MACHINE_PITCH_RAD = (26 * Math.PI) / 180;
const TRAY_GAP_M = 0.03;
const TRAY_LIMIT = 8;

/** How much of the window the machine may fill along its limiting side: the rest is a thin margin. */
const MACHINE_FILL = 0.94;

/** At most this many of a machine's vertices are used to fit the camera. */
const FIT_POINTS = 6000;

/** The world positions of the vertices of everything drawn under `root`, thinned to a few thousand: the shape the camera must keep in view. */
export function vertices_of(root: THREE.Object3D): THREE.Vector3[] {
    root.updateWorldMatrix(true, true);
    const all: THREE.Vector3[] = [];
    root.traverseVisible(node => {
        if (!(node instanceof THREE.Mesh)) return;
        const position = (node.geometry as THREE.BufferGeometry).getAttribute('position');
        for (let i = 0; i < position.count; i++) all.push(new THREE.Vector3().fromBufferAttribute(position, i).applyMatrix4(node.matrixWorld));
    });
    const step = Math.max(1, Math.ceil(all.length / FIT_POINTS));
    return all.filter((_, index) => index % step === 0);
}

/**
 * The camera close in on one machine, from the front and above: as near as it can be with the whole box of the machine
 * in the window, and centred, so the machine fills the window's height or width, whichever limits it.
 * The perspective is solved exactly on the machine's own vertices: none is cut off, and the projected outline is centred.
 */
export function machine_pose(points: readonly THREE.Vector3[], fov_deg: number, aspect: number, yaw_rad = 0, pitch_rad = MACHINE_PITCH_RAD): CameraPose {
    const half_v = Math.tan((fov_deg * Math.PI) / 360) * MACHINE_FILL;
    const half_h = half_v * aspect;
    const [sin_yaw, cos_yaw, sin_pitch, cos_pitch] = [Math.sin(yaw_rad), Math.cos(yaw_rad), Math.sin(pitch_rad), Math.cos(pitch_rad)];
    const toward_eye = new THREE.Vector3(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch);
    const right = new THREE.Vector3(cos_yaw, 0, -sin_yaw);
    const up = new THREE.Vector3(-sin_yaw * sin_pitch, cos_pitch, -cos_yaw * sin_pitch);
    const corners = points;
    const box = new THREE.Box3().setFromPoints([...points]);
    const distance_for = (aim: THREE.Vector3): number => Math.max(...corners.map(corner => {
        const offset = corner.clone().sub(aim);
        const near = offset.dot(toward_eye);
        return Math.max(near + Math.abs(offset.dot(right)) / half_h, near + Math.abs(offset.dot(up)) / half_v);
    }));
    let target = box.getCenter(new THREE.Vector3());
    // The outline of a box seen in perspective is not centred on the box centre; a few corrections of the aim settle it.
    for (let pass = 0; pass < 4; pass++) {
        const distance = distance_for(target);
        const seen = corners.map(corner => { const offset = corner.clone().sub(target); const depth = distance - offset.dot(toward_eye); return [offset.dot(right) / depth, offset.dot(up) / depth] as const; });
        const [xs, ys] = [seen.map(point => point[0]), seen.map(point => point[1])];
        target = target.clone().addScaledVector(right, ((Math.min(...xs) + Math.max(...xs)) / 2) * distance).addScaledVector(up, ((Math.min(...ys) + Math.max(...ys)) / 2) * distance);
    }
    const distance = distance_for(target);
    const eye = target.clone().addScaledVector(toward_eye, distance);
    return { eye: { x: eye.x, y: eye.y, z: eye.z }, target: { x: target.x, y: target.y, z: target.z } };
}

/** Over a parcel, steeply enough that its whole top is in view: that is where the tape and screws are. */
export function parcel_pose(centre: { x: number; y: number; z: number }, size_mm: readonly [number, number, number], fov_deg: number, aspect: number): CameraPose {
    const [w, d, h] = size_mm.map(v => v * MM) as [number, number, number];
    const target = { x: centre.x, y: centre.y + h / 2, z: centre.z };
    const distance = fit_distance(w * 1.5, d * 1.5, fov_deg, aspect, 0.8);
    const pitch = (62 * Math.PI) / 180;
    return { eye: { x: target.x, y: target.y + Math.sin(pitch) * distance, z: target.z + Math.cos(pitch) * distance }, target };
}

/** What lies on the tray in front of a machine: loose blanks and workholding that fit its bed. */
export function tray_items(items: readonly Item[], catalogue: ReadonlyMap<string, ShopEntry>, host_size_mm: readonly [number, number, number]): Item[] {
    const half = bed_half_mm(host_size_mm);
    return items.filter(item => {
        const entry = catalogue.get(item.catalogue_id);
        if (entry === undefined || (item.kind !== 'stock' && item.kind !== 'workholding')) return false;
        if (item.location === 'trash' || (typeof item.location !== 'string' && 'on_machine' in item.location)) return false;
        const size = item.size_mm ?? entry.size_mm;
        return size[0] <= half.x_mm * 2 && size[1] <= half.y_mm * 2;
    }).sort((a, b) => a.name.localeCompare(b.name)).slice(0, TRAY_LIMIT);
}

/** Where each tray thing lies, left to right and centred, as offsets from the tray's centre in metres. */
export function tray_row(widths_m: readonly number[]): number[] {
    const total = widths_m.reduce((sum, width) => sum + width, 0) + TRAY_GAP_M * Math.max(0, widths_m.length - 1);
    let cursor = -total / 2;
    return widths_m.map(width => {
        const centre = cursor + width / 2;
        cursor += width + TRAY_GAP_M;
        return centre;
    });
}

/** The mat the loose things lie on; its name lets a drop on it be recognised. */
export function build_tray(width_m: number, depth_m: number): THREE.Mesh {
    const mat = new THREE.Mesh(new THREE.BoxGeometry(width_m, 0.012, depth_m), new THREE.MeshStandardMaterial({ color: 0x35506b, roughness: 0.9 }));
    mat.name = 'tray';
    return mat;
}
