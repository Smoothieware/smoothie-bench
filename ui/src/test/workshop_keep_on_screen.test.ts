import { describe, expect, it } from 'vitest';

import { shift_inside } from '../workshop/keep_on_screen';

describe('keeping panels on screen', () => {
    it('leaves a panel that fits and pulls back one that spills over either edge', () => {
        expect(shift_inside(100, 200, 800)).toBe(0);
        expect(shift_inside(700, 200, 800)).toBe(-108);
        expect(shift_inside(-30, 200, 800)).toBe(38);
    });
    it('keeps the start reachable when the panel is longer than the window', () => {
        expect(shift_inside(100, 900, 800)).toBe(-92);
    });
});
