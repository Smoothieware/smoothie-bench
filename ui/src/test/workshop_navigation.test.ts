import { describe, expect, it } from 'vitest';

import { address_of, parse_address } from '../workshop/shop_address';
import { bench_drag_places } from '../workshop/use_bench_drag';

describe('bench_drag_places', () => {
    it('moves one place per step and ignores small drags', () => {
        expect(bench_drag_places(40, 1, 4)).toBe(0);
        expect(bench_drag_places(170, 0, 4)).toBe(2);
        expect(bench_drag_places(-90, 2, 4)).toBe(-1);
    });
    it('stays inside the row', () => {
        expect(bench_drag_places(900, 2, 4)).toBe(1);
        expect(bench_drag_places(-900, 2, 4)).toBe(-2);
    });
});

describe('the shop help page', () => {
    it('has an address that round-trips', () => {
        const place = parse_address('robosprout.shop/help');
        expect(place?.view).toBe('help');
        if (place !== null) expect(address_of(place)).toBe('robosprout.shop/help');
    });
});
