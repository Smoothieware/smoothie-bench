// Ours
import type { ViewCamera, ViewportPx } from '@shared-types/generated';

/**
 * Client decimation (plan 12 AR-22 step 4): the screen-space level of a box computed exactly like the server's
 * `bench_workpiece::resolution::view` (`ViewState::raw_level`, `level_of_raw`), so a tile whose level is finer
 * than the screen needs is drawn with every `2^d`-th sample until the server coarsens it. The port is checked
 * against `test/data/screen_level_table.json`, which the Rust test `emit_level_table` produces.
 */

/** Guard band around the frustum (fraction of the half-angle extent), as `FRUSTUM_GUARD`. */
export const FRUSTUM_GUARD = 0.1;

/** Coarsest level (spec 12). */
export const COARSEST_LEVEL = 6;

/** A 3-vector as a tuple (mm, part frame). */
type Vec3 = readonly [number, number, number];

/** An axis-aligned box in the part frame, mm. */
export interface Box3Mm {
    /** Minimum corner. */
    min: Vec3;
    /** Maximum corner. */
    max: Vec3;
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const length = (a: Vec3): number => Math.sqrt(dot(a, a));

/** `glam::DVec3::try_normalize`: `null` for a zero or non-finite length. */
function try_normalize(a: Vec3): Vec3 | null {
    const len = length(a);
    if (!(len > 0) || !Number.isFinite(1 / len)) {
        return null;
    }
    const r = 1 / len;
    const out: Vec3 = [a[0] * r, a[1] * r, a[2] * r];
    return out.every(Number.isFinite) ? out : null;
}

/** A camera prepared for many box queries (the server's `ViewState`). */
export class ViewState {
    private constructor(
        private readonly eye: Vec3,
        private readonly forward: Vec3,
        private readonly right: Vec3,
        private readonly up: Vec3,
        private readonly tan_half_y: number | null,
        private readonly half_height_mm: number,
        private readonly aspect: number,
        private readonly viewport_h: number,
        private readonly widen: readonly [number, number],
    ) {}

    /** Prepares `camera` for `viewport`; `null` for a degenerate camera. */
    public static create(camera: ViewCamera, viewport: ViewportPx): ViewState | null {
        const is_perspective = camera.kind === 'perspective';
        const tan_half_y = is_perspective ? Math.tan(camera.fov_y_deg * Math.PI / 180 * 0.5) : null;
        const half_height_mm = is_perspective ? 0 : camera.height_mm * 0.5;
        const eye: Vec3 = [...camera.position];
        const forward = try_normalize(sub(camera.target, eye));
        if (forward === null) {
            return null;
        }
        let right: Vec3 | null = null;
        for (const candidate of [camera.up, [0, 1, 0], [1, 0, 0]] as Vec3[]) {
            right = try_normalize(cross(forward, candidate));
            if (right !== null) {
                break;
            }
        }
        if (right === null) {
            return null;
        }
        const up = cross(right, forward);
        const viewport_h = Math.max(viewport.height, 1);
        const aspect = Math.max(viewport.width, 1) / viewport_h;
        let widen: [number, number] = [1, 1];
        if (tan_half_y !== null) {
            const tx = tan_half_y * aspect;
            widen = [Math.sqrt(1 + tx * tx), Math.sqrt(1 + tan_half_y * tan_half_y)];
        }
        return new ViewState(eye, forward, right, up, tan_half_y, half_height_mm, aspect, viewport_h, widen);
    }

    /** Whether the box (as its bounding sphere) meets the frustum widened by `FRUSTUM_GUARD`. */
    public sees(box: Box3Mm): boolean {
        const center: Vec3 = [(box.min[0] + box.max[0]) * 0.5, (box.min[1] + box.max[1]) * 0.5, (box.min[2] + box.max[2]) * 0.5];
        const radius = length(sub(box.max, box.min)) * 0.5;
        const rel = sub(center, this.eye);
        const [x, y, z] = [dot(rel, this.right), dot(rel, this.up), dot(rel, this.forward)];
        if (z < -radius) {
            return false;
        }
        const guard = 1 + FRUSTUM_GUARD;
        if (this.tan_half_y !== null) {
            const ty = this.tan_half_y;
            const tx = ty * this.aspect;
            return Math.abs(x) <= Math.max(z, 0) * tx * guard + radius * this.widen[0]
                && Math.abs(y) <= Math.max(z, 0) * ty * guard + radius * this.widen[1];
        }
        return Math.abs(x) <= this.half_height_mm * this.aspect * guard + radius
            && Math.abs(y) <= this.half_height_mm * guard + radius;
    }

    /** Millimetres per screen pixel at the point of the box nearest to the eye (at least 1 µm away). */
    public mm_per_pixel(box: Box3Mm): number {
        if (this.tan_half_y === null) {
            return 2 * this.half_height_mm / this.viewport_h;
        }
        const nearest: Vec3 = [
            Math.min(Math.max(this.eye[0], box.min[0]), box.max[0]),
            Math.min(Math.max(this.eye[1], box.min[1]), box.max[1]),
            Math.min(Math.max(this.eye[2], box.min[2]), box.max[2]),
        ];
        const dist = Math.max(length(sub(nearest, this.eye)), 1e-3);
        return 2 * dist * this.tan_half_y / this.viewport_h;
    }

    /** Raw (unfloored) wanted level of the box, or `null` when the camera does not see it. */
    public raw_level(box: Box3Mm, full_pitch_mm: number, target_pixels_per_cell: number): number | null {
        if (!this.sees(box)) {
            return null;
        }
        return Math.log2(this.mm_per_pixel(box) * target_pixels_per_cell / full_pitch_mm);
    }
}

/** Integer level from a raw level: `clamp(floor(raw), 0, k_max)`; NaN gives `k_max`. */
export function level_of_raw(raw: number, k_max: number, k_min = 0): number {
    if (Number.isNaN(raw)) {
        return k_max;
    }
    return Math.min(Math.max(Math.floor(raw), k_min), k_max);
}

/**
 * The sample step to draw a tile of `tile_level` with when the screen wants `wanted_level`: `2^d` for a tile
 * finer by `d >= 1`, at most half the tile width (so a tile keeps at least one cell); 1 otherwise.
 */
export function decimation_step(tile_level: number, wanted_level: number | null, width: number): number {
    if (wanted_level === null || wanted_level <= tile_level) {
        return 1;
    }
    let step = 2 ** (wanted_level - tile_level);
    while (step > 1 && step * 2 > width) {
        step /= 2;
    }
    return step;
}
