// External
import { describe, expect, it } from 'vitest';

// Ours
import { place_box } from '../workshop/overlay_place';

const host = { left: 0, top: 0, right: 800, bottom: 600 };
const dock = { left: 500, top: 0, right: 800, bottom: 600 };

describe('place_box (Script D numbers)', () => {
    it('keeps a 180 px hint at x=470 clear of a 300 px dock', () => {
        const placed = place_box({ host, viewport: host, occluders: [dock] }, { x: 470, y: 300 }, { width: 180, height: 30 });
        expect(placed.left + 180).toBeLessThanOrEqual(492);
        expect(placed.is_shifted).toBe(true);
    });
    it('leaves a hint alone when nothing is in the way', () => {
        const placed = place_box({ host, viewport: host, occluders: [] }, { x: 400, y: 300 }, { width: 180, height: 30 });
        expect(placed).toEqual({ left: 310, top: 256, is_shifted: false });
    });
    it('goes under the anchor when there is no room above', () => {
        expect(place_box({ host, viewport: host, occluders: [] }, { x: 400, y: 20 }, { width: 100, height: 30 }).top).toBe(34);
    });
});
