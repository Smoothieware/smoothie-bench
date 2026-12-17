import * as THREE from 'three';

/** A rectangle of desk top that receives light: x from x0 to x1, z from z0 to z1, at height y; its normal points up. */
export interface DeskRect { x0: number; x1: number; z0: number; z1: number; y: number }

/** The bulb and its shade as a light source. */
export interface LampSource {
    /** Bulb centre. */
    bulb: THREE.Vector3;
    /** Unit vector from the bulb out of the shade's mouth. */
    axis: THREE.Vector3;
    /** Half angle of the cone the shade lets through, radians. */
    cutoff: number;
    /** Bulb radius, metres: the soft edge of the shadows. */
    radius: number;
}

/** Reflector gain: the shade's white lining sends the light that would go backward out of the mouth. */
const REFLECTOR_GAIN = 1.5;
/** Rays per texel toward different points of the bulb; more rays soften the shadows. */
const BULB_SAMPLES = 5;
/** Exposure: a bulb 0.4 m over the desk lights the spot under it to about 0.75, and 0.25 m to full. */
const STRENGTH = 0.009;

/** Points on the bulb's surface used as the light's extent (a fixed pattern, so a still scene gives a still picture). */
function bulb_points(source: LampSource): THREE.Vector3[] {
    const side = new THREE.Vector3().crossVectors(source.axis, Math.abs(source.axis.y) > 0.9 ? new THREE.Vector3(1, 0, 0) : new THREE.Vector3(0, 1, 0)).normalize();
    const up = new THREE.Vector3().crossVectors(source.axis, side).normalize();
    const points = [source.bulb.clone()];
    for (let index = 0; index < BULB_SAMPLES - 1; index++) {
        const angle = (index / (BULB_SAMPLES - 1)) * Math.PI * 2 + 0.6;
        points.push(source.bulb.clone().addScaledVector(side, Math.cos(angle) * source.radius).addScaledVector(up, Math.sin(angle) * source.radius));
    }
    return points;
}

/** Clips the running interval [near, far] (packed in `span`) to one slab of a box; false when it becomes empty. */
function clip_slab(span: Float64Array, origin: number, direction: number, low: number, high: number): boolean {
    if (Math.abs(direction) < 1e-12) return origin >= low && origin <= high;
    let t0 = (low - origin) / direction;
    let t1 = (high - origin) / direction;
    if (t0 > t1) { const swap = t0; t0 = t1; t1 = swap; }
    if (t0 > span[0]!) span[0] = t0;
    if (t1 < span[1]!) span[1] = t1;
    return span[0]! <= span[1]!;
}
/** Scratch interval for `segment_hits_box`, reused across calls (the trace is synchronous). */
const SPAN = new Float64Array(2);

/**
 * Whether the segment from (px, py, pz) along the unit direction (dx, dy, dz) crosses the box before `length`: the slab test
 * on plain numbers, so the trace's inner loop allocates nothing (it runs hundreds of thousands of times per lamp).
 */
function segment_hits_box(px: number, py: number, pz: number, dx: number, dy: number, dz: number, length: number, box: THREE.Box3): boolean {
    SPAN[0] = 0;
    SPAN[1] = length - 1e-4;
    return clip_slab(SPAN, px, dx, box.min.x, box.max.x) && clip_slab(SPAN, py, dy, box.min.y, box.max.y) && clip_slab(SPAN, pz, dz, box.min.z, box.max.z);
}

/** Whether any of the boxes stops the segment (allocation free). */
function any_hit(boxes: readonly THREE.Box3[], px: number, py: number, pz: number, dx: number, dy: number, dz: number, length: number): boolean {
    for (const box of boxes) if (segment_hits_box(px, py, pz, dx, dy, dz, length, box)) return true;
    return false;
}

/** Whether the segment from one point to another crosses any box. */
export function is_blocked(from: THREE.Vector3, to: THREE.Vector3, boxes: readonly THREE.Box3[]): boolean {
    const dx = to.x - from.x, dy = to.y - from.y, dz = to.z - from.z;
    const length = Math.hypot(dx, dy, dz);
    if (length < 1e-9) return false;
    return any_hit(boxes, from.x, from.y, from.z, dx / length, dy / length, dz / length, length);
}

/**
 * The boxes that can shade this desk from this bulb: a ray from a desk texel to the bulb stays inside the box spanned by the
 * desk rectangle and the bulb, so anything outside it (other benches, the wall, things below the top) is dropped before the
 * per-texel loop. A culling broad phase: the result is identical, the work scales with what stands on this desk only.
 */
export function desk_occluders(source: LampSource, desk: DeskRect, boxes: readonly THREE.Box3[]): THREE.Box3[] {
    const reach = new THREE.Box3(
        new THREE.Vector3(Math.min(desk.x0, source.bulb.x - source.radius), desk.y, Math.min(desk.z0, source.bulb.z - source.radius)),
        new THREE.Vector3(Math.max(desk.x1, source.bulb.x + source.radius), Math.max(desk.y, source.bulb.y + source.radius), Math.max(desk.z1, source.bulb.z + source.radius)),
    );
    return boxes.filter(box => box.intersectsBox(reach));
}

/**
 * Traces the light of the lamp onto the desk top, texel by texel: a ray from each texel back to the bulb's sample points,
 * stopped by boxes standing on the desk (hard-edged parts blur through the bulb's size), weighted by the shade's cone,
 * the surface angle and the square of the distance. Returns nx*ny irradiances (row 0 is the rectangle's far edge, z1) in 0..1.
 */
export function trace_desk(source: LampSource, desk: DeskRect, occluders: readonly THREE.Box3[], nx: number, ny: number): Float32Array {
    const out = new Float32Array(nx * ny);
    const points = bulb_points(source);
    const shading = desk_occluders(source, desk, occluders);
    const cos_cut = Math.cos(source.cutoff);
    const cos_soft = Math.cos(source.cutoff * 0.8);
    const texel = new THREE.Vector3();
    const way = new THREE.Vector3();
    for (let row = 0; row < ny; row++) {
        texel.z = desk.z1 - ((row + 0.5) / ny) * (desk.z1 - desk.z0);
        for (let column = 0; column < nx; column++) {
            texel.x = desk.x0 + ((column + 0.5) / nx) * (desk.x1 - desk.x0);
            texel.y = desk.y + 0.0015; // Just above the top, so the desk does not shade itself.
            let sum = 0;
            for (const point of points) {
                way.subVectors(texel, point);
                const distance = way.length();
                if (distance < 1e-6) continue;
                way.divideScalar(distance);
                const along = way.dot(source.axis);
                if (along <= cos_cut) continue; // Behind the shade's rim.
                const cone = along >= cos_soft ? 1 : (along - cos_cut) / (cos_soft - cos_cut);
                const surface = -way.y;
                if (surface <= 0) continue;
                if (shading.length > 0 && any_hit(shading, point.x, point.y, point.z, way.x, way.y, way.z, distance)) continue;
                sum += (cone * cone * (3 - 2 * cone) * surface) / Math.max(distance * distance, 0.01);
            }
            out[row * nx + column] = Math.min(1, (sum / points.length) * STRENGTH * REFLECTOR_GAIN * 9);
        }
    }
    return out;
}

/** Packs irradiances into warm RGBA bytes for an additive texture. */
export function warm_pixels(irradiance: Float32Array): Uint8Array<ArrayBuffer> {
    const out = new Uint8Array(irradiance.length * 4);
    irradiance.forEach((value, index) => {
        const e = Math.pow(value, 0.8);
        out[index * 4] = Math.round(255 * e * 0.62);
        out[index * 4 + 1] = Math.round(255 * e * 0.5);
        out[index * 4 + 2] = Math.round(255 * e * 0.26);
        out[index * 4 + 3] = 255;
    });
    return out;
}
