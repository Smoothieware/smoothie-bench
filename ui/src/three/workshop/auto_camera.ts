// External
import * as THREE from 'three';

// Ours
import type { CameraPose } from './camera_levels';
import { machine_pose } from './machine_view';

/** Pixels of the canvas hidden by things on the left and top. The right dock is handled by the view shift. */
export interface Insets { left: number; top: number }

/** How much of the uncovered rectangle the workpiece may fill. */
const AUTO_FILL = 0.84;
/** Never frame less than this (metres), so a tiny part keeps the tool and its surroundings readable. */
const SMALLEST_SPAN_M = 0.06;
/** The field shown around the tool when there is nothing to work on, and when following it (metres, half). */
export const TOOL_FIELD_HALF_M = 0.075;

/**
 * The points the auto camera keeps in view, in room metres: the workpiece with room above it for the tool.
 * The tool only widens the frame when it is near the work, so a parked spindle cannot shrink the workpiece.
 */
export function framed_points(work: readonly THREE.Vector3[], tip: THREE.Vector3 | null): THREE.Vector3[] | null {
    const box = new THREE.Box3();
    for (const point of work) box.expandByPoint(point);
    if (box.isEmpty()) return null;
    const size = box.getSize(new THREE.Vector3());
    const span = Math.max(size.x, size.y, size.z, SMALLEST_SPAN_M);
    const centre = box.getCenter(new THREE.Vector3());
    // Widen tiny parts on the table plane only: padding a thin part in height would shrink it on screen.
    const floor = new THREE.Vector3(SMALLEST_SPAN_M / 2, 0, SMALLEST_SPAN_M / 2);
    box.expandByPoint(centre.clone().add(floor)).expandByPoint(centre.clone().sub(floor));
    // A tool lifted to a safe height still counts as working; one parked to the side does not.
    const near = tip !== null && box.clone().expandByVector(new THREE.Vector3(span / 4, span / 2, span / 4)).containsPoint(tip);
    box.max.y += Math.max(0.02, span / 5);
    if (near) box.expandByPoint(tip);
    return corners(box);
}

/** The eight corners of a box. */
export function corners(box: THREE.Box3): THREE.Vector3[] {
    const points: THREE.Vector3[] = [];
    for (const x of [box.min.x, box.max.x]) {
        for (const y of [box.min.y, box.max.y]) {
            for (const z of [box.min.z, box.max.z]) points.push(new THREE.Vector3(x, y, z));
        }
    }
    return points;
}

interface ShiftRequest { insets: Insets; distance: number; fov_deg: number; height: number; right: THREE.Vector3; up: THREE.Vector3 }

/** Move the eye and target by this so what was centred lands in the middle of what the insets leave free. */
export function inset_shift({ insets, distance, fov_deg, height, right, up }: ShiftRequest): THREE.Vector3 {
    const pixel = 2 * distance * Math.tan(fov_deg * Math.PI / 360) / height;
    return right.clone().multiplyScalar(-insets.left / 2 * pixel).addScaledVector(up, insets.top / 2 * pixel);
}

interface FrameRequest {
    points: readonly THREE.Vector3[];
    fov_deg: number;
    /** The canvas width left of the dock, and its full height, in pixels. */
    width: number;
    height: number;
    insets: Insets;
    yaw_rad: number;
    pitch_rad: number;
}

/** The pose that fills the free rectangle with the points, seen from the player's chosen angle. */
export function auto_pose({ points, fov_deg, width, height, insets, yaw_rad, pitch_rad }: FrameRequest): CameraPose {
    const free_width = Math.max(1, width - insets.left), free_height = Math.max(1, height - insets.top);
    const fitted = machine_pose(points, fov_deg, free_width / free_height, yaw_rad, pitch_rad, [], AUTO_FILL * free_height / height);
    const eye = new THREE.Vector3().copy(fitted.eye), target = new THREE.Vector3().copy(fitted.target);
    const back = eye.clone().sub(target);
    const right = new THREE.Vector3(back.z, 0, -back.x).normalize();
    const up = back.clone().normalize().cross(right);
    const shift = inset_shift({ insets, distance: back.length(), fov_deg, height, right, up });
    return { eye: eye.add(shift), target: target.add(shift) };
}

/** Reads what `data-camera-cover="left|top"` elements hide of the canvas, at most five times a second. */
export function cover_reader(canvas: HTMLCanvasElement, now: () => number = () => performance.now()): () => Insets {
    let value: Insets = { left: 0, top: 0 };
    let read_at = -Infinity;
    return () => {
        if (now() - read_at < 200) return value;
        read_at = now();
        const view = canvas.getBoundingClientRect();
        value = { left: 0, top: 0 };
        for (const element of Array.from(canvas.parentElement?.querySelectorAll('[data-camera-cover]') ?? [])) {
            const rect = element.getBoundingClientRect();
            if (!rect.width || !rect.height) continue;
            if (element.getAttribute('data-camera-cover') === 'left') value.left = Math.max(value.left, Math.min(view.width / 2, rect.right - view.left));
            else value.top = Math.max(value.top, Math.min(view.height / 4, rect.bottom - view.top));
        }
        return value;
    };
}
