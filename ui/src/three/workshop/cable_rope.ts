import { cable_points } from './workshop_layout';

/** A point of the rope in scene metres. */
export interface RopePoint { x: number; y: number; z: number }

/** Segments of a wired pendant's cable (plan 21.10: 40 to 80). */
export const ROPE_SEGMENTS = 48;
const STEPS = 240;
const CONSTRAINT_PASSES = 12;
/** Velocity kept per step; below 1 so the rope comes to rest. */
const DAMPING = 0.92;
const GRAVITY_PER_STEP = 0.0009;
/** Radius and turns of the coil drawn along the rope. */
const COIL_RADIUS_M = 0.012;
const COIL_TURNS = 26;
const SAMPLES_PER_TURN = 8;

function distance(a: RopePoint, b: RopePoint): number { return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z); }

/**
 * Where a rope of `length_m` hung between two fixed ends comes to rest: a Verlet integration with gravity, equal
 * segment lengths and a floor. Deterministic. A gap longer than the rope gives a straight, stretched cable.
 */
export function settle_rope(from: RopePoint, to: RopePoint, length_m: number, floor_y: number, segments = ROPE_SEGMENTS): RopePoint[] {
    const span = distance(from, to);
    const points = cable_points(from, to, Math.max(length_m, span), segments, floor_y);
    if (length_m <= span) return cable_points(from, to, span, segments, floor_y);
    const previous = points.map(point => ({ ...point }));
    const rest = length_m / segments;
    for (let step = 0; step < STEPS; step += 1) {
        for (let i = 1; i < segments; i += 1) {
            const point = points[i];
            const before = previous[i];
            if (point === undefined || before === undefined) continue;
            const next = { x: point.x + (point.x - before.x) * DAMPING, y: point.y + (point.y - before.y) * DAMPING - GRAVITY_PER_STEP, z: point.z + (point.z - before.z) * DAMPING };
            previous[i] = { ...point };
            points[i] = next;
        }
        for (let pass = 0; pass < CONSTRAINT_PASSES; pass += 1) {
            for (let i = 0; i < segments; i += 1) {
                const a = points[i];
                const b = points[i + 1];
                if (a === undefined || b === undefined) continue;
                const gap = distance(a, b);
                if (gap < 1e-9) continue;
                const pull = (gap - rest) / gap;
                const a_free = i > 0 ? 1 : 0;
                const b_free = i + 1 < segments ? 1 : 0;
                const share = a_free + b_free;
                if (share === 0) continue;
                for (const axis of ['x', 'y', 'z'] as const) {
                    const move = (b[axis] - a[axis]) * pull / share;
                    a[axis] += move * a_free;
                    b[axis] -= move * b_free;
                }
            }
            for (let i = 1; i < segments; i += 1) {
                const point = points[i];
                if (point !== undefined && point.y < floor_y) point.y = floor_y;
            }
        }
    }
    return points;
}

/** The coiled outline drawn along a settled rope; the ends stay on the rope. */
export function coil_along(rope: readonly RopePoint[]): RopePoint[] {
    const total = COIL_TURNS * SAMPLES_PER_TURN;
    const result: RopePoint[] = [];
    for (let i = 0; i <= total; i += 1) {
        const t = i / total * (rope.length - 1);
        const index = Math.min(rope.length - 2, Math.floor(t));
        const a = rope[index];
        const b = rope[index + 1];
        if (a === undefined || b === undefined) continue;
        const f = t - index;
        const along = { x: b.x - a.x, y: b.y - a.y, z: b.z - a.z };
        const flat = Math.hypot(along.x, along.z);
        // Two directions across the rope; a vertical stretch uses the x axis.
        const side = flat < 1e-9 ? { x: 1, z: 0 } : { x: -along.z / flat, z: along.x / flat };
        const fade = Math.min(1, i / SAMPLES_PER_TURN, (total - i) / SAMPLES_PER_TURN);
        const angle = i / SAMPLES_PER_TURN * Math.PI * 2;
        const across = Math.cos(angle) * COIL_RADIUS_M * fade;
        result.push({ x: a.x + along.x * f + side.x * across, y: a.y + along.y * f + Math.sin(angle) * COIL_RADIUS_M * fade, z: a.z + along.z * f + side.z * across });
    }
    return result;
}
