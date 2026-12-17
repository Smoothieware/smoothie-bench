// External
import type * as THREE from 'three';

// Ours
import type { DeskRect, LampSource } from './task_lamp_light';

/** One traced picture of a lamp's light on a desk, ready for a texture. */
export interface LampPicture { nx: number; ny: number; pixels: Uint8Array<ArrayBuffer> }

/** At most this many pictures are kept (six lamps, coarse and fine, plus a few recent poses while one is dragged). */
const CAPACITY = 32;

/** Rounds to 0.1 mm (or 0.1 milliradian), well below a texel: two poses that draw the same picture share a key. */
const r = (value: number): string => (Math.round(value * 1e4) / 1e4).toString();

/**
 * Everything the traced picture depends on, as a string: the bulb, the shade's axis and cut-off, the desk rectangle, the
 * picture size and every box that can shade it. Equal keys mean an identical trace, so the cache is exact, not approximate.
 */
export function lamp_picture_key(source: LampSource, desk: DeskRect, occluders: readonly THREE.Box3[], nx: number, ny: number): string {
    const parts = [nx, ny, r(source.bulb.x), r(source.bulb.y), r(source.bulb.z), r(source.axis.x), r(source.axis.y), r(source.axis.z), r(source.cutoff), r(source.radius),
        r(desk.x0), r(desk.x1), r(desk.z0), r(desk.z1), r(desk.y)];
    for (const box of occluders) parts.push(r(box.min.x), r(box.min.y), r(box.min.z), r(box.max.x), r(box.max.y), r(box.max.z));
    return parts.join(',');
}

/**
 * Memoises traced lamp light. A room rebuild recreates every lamp, and tracing one desk at full detail costs hundreds of
 * milliseconds; with nothing moved the rebuilt lamp now finds its picture here. Least recently used pictures are dropped.
 */
export class LampLightCache {
    private readonly pictures = new Map<string, LampPicture>();
    public hits = 0;
    public misses = 0;

    public get(key: string): LampPicture | undefined {
        const picture = this.pictures.get(key);
        if (picture === undefined) { this.misses++; return undefined; }
        this.hits++;
        // Re-insert: Map order is the recency order.
        this.pictures.delete(key);
        this.pictures.set(key, picture);
        return picture;
    }

    public set(key: string, picture: LampPicture): void {
        this.pictures.delete(key);
        this.pictures.set(key, picture);
        while (this.pictures.size > CAPACITY) {
            const oldest = this.pictures.keys().next().value;
            if (oldest === undefined) break;
            this.pictures.delete(oldest);
        }
    }

    public get size(): number { return this.pictures.size; }
}
