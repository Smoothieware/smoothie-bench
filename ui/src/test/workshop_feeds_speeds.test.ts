import { describe, expect, it } from 'vitest';
import { feeds_and_speeds } from '../workshop/feeds_speeds';

describe('feeds_and_speeds', () => {
    it('computes rpm and feed for a 6 mm two flute cutter', () => {
        const result = feeds_and_speeds({ diameter_mm: 6, flutes: 2, surface_speed_m_min: 100, chip_load_mm: 0.05 });
        expect(result).toEqual({ rpm: 5305, feed_mm_min: 531 });
    });
    it('refuses non-positive or non-finite input', () => {
        expect(feeds_and_speeds({ diameter_mm: 0, flutes: 2, surface_speed_m_min: 100, chip_load_mm: 0.05 })).toBeNull();
        expect(feeds_and_speeds({ diameter_mm: 6, flutes: Number.NaN, surface_speed_m_min: 100, chip_load_mm: 0.05 })).toBeNull();
    });
});
