// External
import { describe, expect, it } from 'vitest';

// Ours
import { shift_into, usable_rect } from '../workshop/usable_rect';

const full = { left: 0, top: 0, right: 800, bottom: 600 };

describe('usable_rect', () => {
    it('insets the host by 8 px once', () => {
        expect(usable_rect({ host: full, viewport: full, occluders: [] })).toEqual({ left: 8, top: 8, right: 792, bottom: 592 });
    });
    it('leaves out a 300 px dock on the right (Script D numbers)', () => {
        const rect = usable_rect({ host: full, viewport: full, occluders: [{ left: 500, top: 50, right: 800, bottom: 560 }] });
        expect(rect.right).toBe(492);
    });
    it('a 180 px hint at x=470 is shifted left to stay clear of the dock', () => {
        const rect = usable_rect({ host: full, viewport: full, occluders: [{ left: 500, top: 50, right: 800, bottom: 560 }] });
        expect(shift_into(470, 180, rect.left, rect.right)).toBe(-158);
    });
    it('follows a zoomed viewport smaller than the host', () => {
        expect(usable_rect({ host: full, viewport: { left: 0, top: 0, right: 400, bottom: 300 }, occluders: [] }).right).toBe(392);
    });
    it('never has a negative size', () => {
        const rect = usable_rect({ host: { left: 0, top: 0, right: 10, bottom: 10 }, viewport: full, occluders: [] });
        expect(rect.right).toBeGreaterThanOrEqual(rect.left);
    });
});
