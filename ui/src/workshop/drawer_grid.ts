import type { Point } from './hand_intent';

interface Box extends Point { hw: number; hd: number }
interface Layout {
    inner: Point;
    width: number;
    depth: number;
    obstacles: readonly Box[];
    pitch: number;
    peg?: boolean;
}

/** Occupied centre cells for one orientation of an incoming item. Touching edges are legal. */
export class DrawerGrid {
    private readonly rows: { y: number; free: number[] }[] = [];

    public constructor({ inner, width, depth, obstacles, pitch, peg }: Layout) {
        const left_edge = peg ? 0 : width / 2;
        const front = peg ? 0 : depth / 2;
        const first = Math.ceil(left_edge / pitch);
        const last = Math.floor((inner.x - width + left_edge) / pitch);
        if (last < first) return;
        for (let y = Math.ceil(front / pitch) * pitch; y <= inner.y - depth + front; y += pitch) {
            const occupied = new Uint8Array(last + 1);
            for (const o of obstacles) {
                if (Math.abs(y - o.y) >= o.hd + depth / 2) continue;
                const left = Math.floor((o.x - o.hw - width / 2) / pitch) + 1;
                const right = Math.ceil((o.x + o.hw + width / 2) / pitch);
                occupied.fill(1, Math.max(first, left), Math.max(0, right));
            }
            const free: number[] = [];
            for (let x = first; x <= last; x++) if (!occupied[x]) free.push(x * pitch);
            if (free.length) this.rows.push({ y, free });
        }
    }

    /** The nearest legal column on each row bounds the search. Equal distances favour row, then column. */
    public nearest(want: Point): Point | null {
        let best: Point | null = null;
        let distance = Infinity;
        for (const { y, free } of this.rows) {
            const dy = (y - want.y) ** 2;
            if (dy > distance) continue;
            let lo = 0, hi = free.length;
            while (lo < hi) {
                const mid = Math.floor((lo + hi) / 2);
                if (free[mid]! < want.x) lo = mid + 1;
                else hi = mid;
            }
            for (const x of [free[lo - 1], free[lo]]) {
                if (x === undefined) continue;
                const squared = dy + (x - want.x) ** 2;
                if (squared >= distance) continue;
                best = { x, y };
                distance = squared;
            }
        }
        return best;
    }
}
