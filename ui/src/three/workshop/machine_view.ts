// External
import * as THREE from 'three';

// Ours
import { pendant_for, slot_index } from '../../workshop/links';
import type { Item, ShopEntry, Workshop } from '@shared-types/generated';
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

/**
 * Local boxes rotate with each component. Unlike taking every Nth vertex, this
 * retains small protrusions on a detailed machine and ignores triangle density.
 * Measure once at the final room layout, before the tray starts travelling.
 */
export function vertices_of(root: THREE.Object3D): THREE.Vector3[] {
    root.updateWorldMatrix(true, true);
    const points: THREE.Vector3[] = [];
    root.traverseVisible(node => {
        if (!(node instanceof THREE.Mesh) || node.name === 'real_workpiece' || node.userData.room_tile || node.userData.probe_mark) return;
        for (let part: THREE.Object3D | null = node; part; part = part.parent) {
            if (part.userData.measurement || part.userData.ignore_fit || part.name === 'label') return;
            if (part === root) break;
        }
        const material: THREE.Material | THREE.Material[] = node.material;
        if (!(Array.isArray(material) ? material : [material]).some(m => m.visible && m.opacity > 0)) return;
        const geometry: THREE.BufferGeometry = node.geometry;
        if (!geometry.getAttribute('position')?.count) return;
        if (!geometry.boundingBox) geometry.computeBoundingBox();
        const box = geometry.boundingBox;
        if (!box || box.isEmpty()) return;
        for (const x of [box.min.x, box.max.x]) {
            for (const y of [box.min.y, box.max.y]) {
                for (const z of [box.min.z, box.max.z]) {
                    const point = new THREE.Vector3(x, y, z).applyMatrix4(node.matrixWorld);
                    if (Number.isFinite(point.x + point.y + point.z)) points.push(point);
                }
            }
        }
    });
    return points;
}

/**
 * For an axis with half-angle tangent h, a vertex fits when
 * |x - centre| <= h * (distance - z). Intersect these intervals to
 * solve the minimum distance directly, even for an asymmetric machine.
 */
function distance_for(values: Float64Array, depths: Float64Array, h: number): number {
    let high = -Infinity, low = -Infinity;
    for (let i = 0; i < values.length; i++) {
        const extent = values[i]! / h, z = depths[i]!;
        high = Math.max(high, z + extent);
        low = Math.max(low, z - extent);
    }
    return (high + low) / 2;
}

/**
 * Centre the projected silhouette, including on the axis with room to spare.
 * The sum of the two screen extremes decreases monotonically as we slide the
 * camera. Solve the current pair exactly, bracketing the answer if they change.
 */
function centre_for(values: Float64Array, depths: Float64Array): number {
    let low = -Infinity, high = Infinity, centre = 0;
    for (let pass = 0; pass < 24; pass++) {
        let left = Infinity, right = -Infinity, a = 0, b = 0;
        for (let i = 0; i < values.length; i++) {
            const screen = (values[i]! - centre) / depths[i]!;
            if (screen < left) { left = screen; a = i; }
            if (screen > right) { right = screen; b = i; }
        }
        if (Math.abs(left + right) < 1e-8) break;
        if (left + right > 0) low = centre;
        else high = centre;
        const next = (values[a]! * depths[b]! + values[b]! * depths[a]!) / (depths[a]! + depths[b]!);
        centre = next > low && next < high ? next : (low + high) / 2;
    }
    return centre;
}

/** Front, orbit and dock resize all use the same perspective fit. */
export function machine_pose(points: readonly THREE.Vector3[], fov_deg: number, aspect: number, yaw_rad = 0, pitch_rad = MACHINE_PITCH_RAD, handwheel: readonly THREE.Vector3[] = [], fill = MACHINE_FILL): CameraPose {
    const half_v = Math.tan((fov_deg * Math.PI) / 360) * fill;
    const half_h = half_v * (Number.isFinite(aspect) && aspect > 0 ? aspect : 1);
    const [sy, cy, sp, cp] = [Math.sin(yaw_rad), Math.cos(yaw_rad), Math.sin(pitch_rad), Math.cos(pitch_rad)];
    const toward_eye = new THREE.Vector3(sy * cp, sp, cy * cp);
    const right = new THREE.Vector3(cy, 0, -sy);
    const up = new THREE.Vector3(-sy * sp, cp, -cy * sp);
    const bounds = new THREE.Box3();
    for (const point of points) bounds.expandByPoint(point);
    const target = bounds.getCenter(new THREE.Vector3());
    const offset = new THREE.Vector3();
    const x = new Float64Array(points.length), y = new Float64Array(points.length), z = new Float64Array(points.length);
    let distance = points.length ? (fill === MACHINE_FILL ? 0.05 : 0.00001) : 1;
    for (let i = 0; i < points.length; i++) {
        offset.copy(points[i]!).sub(target);
        x[i] = offset.dot(right);
        y[i] = offset.dot(up);
        z[i] = offset.dot(toward_eye);
        // Keep even the nearest tip beyond RoomCamera's near plane.
        distance = Math.max(distance, z[i]! / 0.94 + (fill === MACHINE_FILL ? 0.002 : 0.00001));
    }
    if (points.length) {
        distance = Math.max(distance, distance_for(x, z, half_h), distance_for(y, z, half_v));
        const origin = target.clone();
        const depths = new Float64Array(z.length);
        const limit = distance * 1.35;
        // A linked handwheel may need a little extra distance. Only the machine
        // defines the centre. Cap the pullback for unusually wide trays.
        for (let pass = 0; pass < 4; pass++) {
            for (let i = 0; i < z.length; i++) depths[i] = distance - z[i]!;
            target.copy(origin).addScaledVector(right, centre_for(x, depths)).addScaledVector(up, centre_for(y, depths));
            if (!handwheel.length || distance >= limit || pass === 3) break;
            let needed = distance;
            for (const point of handwheel) {
                offset.copy(point).sub(target);
                const extent = Math.max(Math.abs(offset.dot(right)) / half_h, Math.abs(offset.dot(up)) / half_v);
                needed = Math.max(needed, offset.dot(toward_eye) + extent);
            }
            if (needed <= distance + 1e-5) break;
            distance = Math.min(limit, needed);
        }
    }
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

/** Use the same tray contents and order for pointer hits and keyboard navigation. */
export function machine_tray(shop: Workshop, host: string, catalogue: ReadonlyMap<string, ShopEntry>): Item[] {
    const host_item = shop.items[host];
    if (!host_item) return [];
    const machine = catalogue.get(host_item.catalogue_id);
    if (!machine) return [];
    const items = Object.values(shop.items).filter((item): item is Item => !!item);
    const loose = tray_items(items, catalogue, machine.size_mm);
    const lathe = machine.tags.includes('lathe');
    if (lathe || machine.tags.some(tag => tag === 'mill' || tag === 'router')) {
        const collet = machine.compat.find(key => key.startsWith('collet:'));
        const cutters = items.filter(item => {
            if (item.kind !== 'tool' || typeof item.location === 'string') return false;
            if (!('surface' in item.location || 'wall' in item.location || 'drawer' in item.location)) return false;
            const tool = catalogue.get(item.catalogue_id);
            if (lathe) return !!tool?.sim_tool && tool.category === 'lathe';
            if (!tool || !(tool.tags?.includes('tool_setter') || (tool.sim_tool && (tool.category === 'cutting_tools' || tool.tags?.includes('tool_probe'))))) return false;
            const required = tool.compat.find(key => key.startsWith('collet:'));
            return !required || !collet || collet === required;
        });
        // One of each, the probe and height sensor first: spares must not push a different tool off the tray.
        const here = slot_index(shop, host_item);
        const by_catalogue = new Map<string, Item>();
        for (const cutter of cutters) {
            const previous = by_catalogue.get(cutter.catalogue_id);
            // A spare on another bench must not hide the tool delivered beside this machine.
            if (here !== null && previous && slot_index(shop, previous) === here && slot_index(shop, cutter) !== here) continue;
            by_catalogue.set(cutter.catalogue_id, cutter);
        }
        const one_each = [...by_catalogue.values()];
        const is_cutter = (item: Item): number => Number(catalogue.get(item.catalogue_id)?.category === 'cutting_tools');
        one_each.sort((a, b) => is_cutter(a) - is_cutter(b));
        loose.push(...one_each.slice(0, TRAY_LIMIT - loose.length));
    }
    const pendant = pendant_for(shop, host);
    // Keep the handwheel near the centre, even on a crowded tray.
    if (pendant) loose.splice(Math.floor(loose.length / 2), 0, pendant);
    return loose;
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
