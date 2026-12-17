// Ours
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import type { FocusLevel } from '../../workshop/tuning';
import type { BenchFrame, Vec3 } from './workshop_layout';
import { drawer_rows, drawer_travel_m, TABLE_HEADROOM_M, wall_top_y } from './workshop_layout';

/** A camera pose: where the eye is and what it looks at. */
export interface CameraPose { eye: Vec3; target: Vec3 }

const DEG = Math.PI / 180;

/** Distance at which `extent` metres fill `fraction` of a vertical field of view, for an aspect ratio. */
export function fit_distance(extent_w: number, extent_h: number, fov_deg: number, aspect: number, fraction: number): number {
    const half_v = Math.tan((fov_deg * DEG) / 2);
    const needed_h = extent_h / (2 * half_v * fraction);
    const needed_w = extent_w / (2 * half_v * aspect * fraction);
    return Math.max(needed_h, needed_w);
}

/** The pose for one focus level on one bench (plan 21 section 21.3). A narrow window pulls back instead of cropping. */
export function pose_for(level: FocusLevel, frame: BenchFrame, fov_deg: number, aspect: number, row: readonly BenchFrame[] = [frame], open_drawer = -1): CameraPose {
    const centre_x = frame.left_x + frame.width / 2;
    const top = wall_top_y(frame);
    switch (level) {
        case 'surface': {
            const target = { x: centre_x, y: frame.height + (frame.leg_m > 0 ? TABLE_HEADROOM_M / 3 : 0), z: 0.05 };
            const distance = fit_distance(frame.width * 1.05, frame.depth * 1.15, fov_deg, aspect, 0.75);
            const pitch = WORKSHOP_TUNING.surface_pitch_deg * DEG;
            return { eye: { x: centre_x, y: target.y + Math.sin(pitch) * distance, z: target.z + Math.cos(pitch) * distance }, target };
        }
        case 'wall': {
            // Aim a little above the board's middle so the top row clears the toolbar.
            const wall_h = frame.wall_rows * WORKSHOP_TUNING.wall_pitch_m;
            const target = { x: centre_x, y: top - wall_h / 2 + wall_h * 0.07, z: -frame.depth / 2 };
            const distance = fit_distance(frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m, wall_h * 1.14, fov_deg, aspect, 0.85);
            return { eye: { x: centre_x, y: target.y, z: target.z + distance }, target };
        }
        case 'drawers': {
            const inner = frame.drawer_inner_mm[open_drawer];
            if (inner !== undefined) {
                // A drawer is out: look down into its tray from the front (plan 21 section 21.3).
                const travel = drawer_travel_m(frame, open_drawer);
                const rows = drawer_rows(frame)[open_drawer] ?? { top: frame.height, bottom: frame.height - 0.15 };
                const target = { x: frame.left_x + frame.width / 2, y: (rows.top + rows.bottom) / 2, z: frame.depth / 2 + travel / 2 };
                const distance = fit_distance(frame.width + 0.1, travel + 0.5, fov_deg, aspect, 0.7);
                const pitch = 65 * DEG;
                return { eye: { x: target.x, y: target.y + Math.sin(pitch) * distance, z: target.z + Math.cos(pitch) * distance }, target };
            }
            const unit = frame.height - WORKSHOP_TUNING.top_thickness_m;
            const target = { x: centre_x, y: frame.height - WORKSHOP_TUNING.top_thickness_m - unit / 2, z: frame.depth / 2 };
            const distance = fit_distance(frame.width, unit * 1.3, fov_deg, aspect, 0.85);
            const pitch = 20 * DEG;
            return { eye: { x: centre_x, y: target.y + Math.sin(pitch) * distance, z: target.z + Math.cos(pitch) * distance }, target };
        }
        case 'row': {
            // Every bench of the room side by side.
            const left = Math.min(...row.map(bench => bench.left_x));
            const right = Math.max(...row.map(bench => bench.left_x + bench.width));
            const height = Math.max(...row.map(wall_top_y));
            const target = { x: (left + right) / 2, y: height * 0.55, z: 0 };
            const distance = fit_distance((right - left) * 1.1, height, fov_deg, aspect, 0.9);
            const pitch = WORKSHOP_TUNING.overview_pitch_deg * DEG;
            return { eye: { x: target.x, y: target.y + Math.sin(pitch) * distance, z: target.z + Math.cos(pitch) * distance }, target };
        }
        case 'overview': {
            const height = top - 0;
            const target = { x: centre_x, y: height * 0.55, z: 0 };
            const distance = fit_distance(frame.width * 1.15, height, fov_deg, aspect, 0.88);
            const pitch = WORKSHOP_TUNING.overview_pitch_deg * DEG;
            return { eye: { x: centre_x, y: Math.max(WORKSHOP_TUNING.overview_eye_m, target.y + Math.sin(pitch) * distance), z: target.z + Math.cos(pitch) * distance }, target };
        }
    }
}

/** Where one level returns to on Escape (plan 21 section 21.2). */
export function level_above(level: FocusLevel): FocusLevel | null {
    return level === 'overview' ? null : 'overview';
}

/** Turn along the short arc so leaving a rear view never flies through the machine. */
export function blend(from: CameraPose, to: CameraPose, t: number): CameraPose {
    const k = t * t * (3 - 2 * t);
    const mix = (a: Vec3, b: Vec3): Vec3 => ({ x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, z: a.z + (b.z - a.z) * k });
    if (t <= 0) return from;
    if (t >= 1) return to;
    const target = mix(from.target, to.target);
    const a = orbit_of(from), b = orbit_of(to);
    const turn = b.yaw - a.yaw;
    const yaw = a.yaw + Math.atan2(Math.sin(turn), Math.cos(turn)) * k;
    const pitch = a.pitch + (b.pitch - a.pitch) * k;
    const distance = a.distance + (b.distance - a.distance) * k;
    const ground = Math.cos(pitch) * distance;
    return { target, eye: {
        x: target.x + Math.sin(yaw) * ground,
        y: target.y + Math.sin(pitch) * distance,
        z: target.z + Math.cos(yaw) * ground,
    } };
}

/** Express an eye relative to its own target, in room axes. */
export function orbit_of({ eye, target }: CameraPose): { yaw: number; pitch: number; distance: number } {
    const x = eye.x - target.x, y = eye.y - target.y, z = eye.z - target.z;
    return { yaw: Math.atan2(x, z), pitch: Math.atan2(y, Math.hypot(x, z)), distance: Math.hypot(x, y, z) };
}
