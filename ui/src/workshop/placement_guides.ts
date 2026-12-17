import type { Point } from './hand_intent';

export const GAP_MM = 0.5;
type Axis = 'x' | 'y';
interface Footprint extends Point { hw: number; hd: number }
interface Guide { id: string; value: number; pixels: number; priority: number }
export type Guides = Partial<Record<Axis, Guide>>;
interface Alignment {
    desired: Footprint;
    size: Point;
    scale: Point;
    neighbours: readonly (Footprint & { id: string })[];
    previous: Guides;
    bypass: boolean;
    bed?: boolean;
}

/** One magnetic constraint on each visible tangent, with separate acquire and release distances. */
export function alignment(input: Alignment): Guides {
    const result: Guides = {};
    if (input.bypass) return result;
    const a = input.desired;
    for (const axis of ['x', 'y'] as const) {
        const scale = input.scale[axis];
        if (!Number.isFinite(scale) || scale < 0.1) continue;
        const [other, half, cross] = axis === 'x' ? ['y', 'hw', 'hd'] as const : ['x', 'hd', 'hw'] as const;
        const options: Guide[] = [];
        const old = input.previous[axis]?.id;
        function add(id: string, value: number, priority: number): void {
            const distance = Math.abs(value - a[axis]);
            const pixels = distance * scale;
            if (distance <= (id === old ? 30 : 20) && pixels <= (id === old ? 13 : 8)) options.push({ id, value, priority, pixels });
        }
        add('min', a[half], 0);
        add('max', input.size[axis] - a[half], 0);
        if (input.bed) add('centre', input.size[axis] / 2, 2);
        for (const b of input.neighbours) {
            if (Math.abs(a[other] - b[other]) > a[cross] + b[cross] + 25) continue;
            add(b.id + ':centre', b[axis], 2);
            for (const sign of [-1, 1]) {
                add(b.id + ':adj:' + sign, b[axis] + sign * (a[half] + b[half] + GAP_MM), 1);
                add(b.id + ':edge:' + sign, b[axis] + sign * (b[half] - a[half]), 3);
            }
        }
        options.sort((a, b) => Number(b.id === old) - Number(a.id === old) || a.pixels - b.pixels || a.priority - b.priority || a.id.localeCompare(b.id));
        if (options[0]) result[axis] = options[0];
    }
    return result;
}

/** Try both constraints, then the closer one, then the other, then raw intent. */
export function alternatives(guides: Guides): Guides[] {
    const { x, y } = guides;
    if (!x || !y) return x || y ? [guides, {}] : [{}];
    return [guides, ...(x.pixels <= y.pixels ? [{ x }, { y }] : [{ y }, { x }]), {}];
}
