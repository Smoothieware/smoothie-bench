import { describe, expect, it } from 'vitest';
import { FineMotion, travel, TurnWheel } from '../workshop/hand_intent';
import { alignment } from '../workshop/placement_guides';
import type { Guides } from '../workshop/placement_guides';

describe('workshop manipulation', () => {
    it('keeps touch slop and ignores another pointer', () => {
        const state = { kind: 'pressed', pointer: 1, x: 0, y: 0, threshold: 9 } as const;
        const move = (clientX: number, pointerId = 1) => travel(state, { clientX, clientY: 0, pointerId });
        expect(move(9)).toBe(state);
        expect(move(10, 2)).toBe(state);
        expect(move(10).kind).toBe('carrying');
    });
    it('clears partial turns on reversal and modifier changes', () => {
        const wheel = new TurnWheel();
        const turn = (deltaY: number, shiftKey = false, deltaMode = 0) => wheel.degrees({ deltaY, deltaMode, shiftKey, deltaX: 0 });
        expect([turn(35), turn(-20), turn(-20), turn(39), turn(1, true), turn(1, true, 1), turn(500)]).toEqual([0, 0, -15, 0, 0, 1, 60]);
    });
    it('rebases precision at a receiver change without rounding deltas', () => {
        const motion = new FineMotion();
        const x = (x: number, fine: boolean, key = 'desk') => motion.update({ key, x, y: 0, fine }).x;
        expect([x(200, false), x(210, true), x(210, false), x(25, true, 'drawer')]).toEqual([200, 201, 201, 25]);
    });
    it('acquires adjacency, retains it, releases it and respects bypass and edge-on projection', () => {
        const snap = (x: number, previous: Guides = {}, scale = 2, bypass = false, hw = 10) => alignment({
            desired: { x, y: 100, hw, hd: 10 }, previous, size: { x: 500, y: 500 },
            neighbours: [{ id: 'case', x: 100, y: 100, hw: 20, hd: 20 }], scale: { x: scale, y: 2 }, bypass,
        });
        const acquired = snap(133);
        expect(acquired.x?.value).toBe(130.5);
        expect(snap(136, acquired).x?.value).toBe(130.5);
        expect(snap(136, acquired, 2, false, 15).x?.value).toBe(135.5);
        expect(snap(138, acquired).x).toBeUndefined();
        expect(snap(133, acquired, 0.09).x).toBeUndefined();
        expect(snap(133, acquired, 2, true)).toEqual({});
    });
});

import { DrawerGrid } from '../workshop/drawer_grid';

it('matches exhaustive drawer search at quarter turns, ties and blocked cells', () => {
    for (const [width, depth] of [[100, 40], [40, 100], [300, 30]] as const) {
        const obstacle = { x: 90, y: 80, hw: 30, hd: 20 };
        const grid = new DrawerGrid({ width, depth, inner: { x: 260, y: 160 }, pitch: 10, obstacles: [obstacle] });
        for (let px = 5; px < 260; px += 10) {
            const want = { x: px, y: 75 };
            let best = null, distance = Infinity;
            for (let y = 0; y <= 160; y += 10) for (let x = 0; x <= 260; x += 10) {
                if (x < width / 2 || x + width / 2 > 260 || y < depth / 2 || y + depth / 2 > 160) continue;
                if (Math.abs(x - 90) < 30 + width / 2 && Math.abs(y - 80) < 20 + depth / 2) continue;
                const d = (x - px) ** 2 + (y - 75) ** 2;
                if (d < distance) { distance = d; best = { x, y }; }
            }
            expect(grid.nearest(want)).toEqual(best);
        }
    }
});
