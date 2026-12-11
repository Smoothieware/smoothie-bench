import { describe, expect, it } from 'vitest';
import { daylight_at, look_for } from '../three/workshop/daylight';

describe('daylight', () => {
    it('is full day at noon and full night at midnight, dimmer at night', () => {
        const noon = daylight_at(12);
        const midnight = daylight_at(0);
        expect(noon.hemisphere).toBeCloseTo(1.1, 6);
        expect(midnight.hemisphere).toBeLessThan(noon.hemisphere);
        expect(midnight.lamp).toBeLessThan(noon.lamp);
    });
    it('changes smoothly through dusk and dawn', () => {
        expect(daylight_at(19).hemisphere).toBeLessThan(daylight_at(17).hemisphere);
        expect(daylight_at(19).hemisphere).toBeGreaterThan(daylight_at(21).hemisphere);
        expect(daylight_at(6.5).hemisphere).toBeLessThan(daylight_at(8).hemisphere);
        expect(daylight_at(25)).toEqual(daylight_at(1));
    });
    it('keeps a fixed mode whatever the hour', () => {
        expect(look_for('day', 2)).toEqual(look_for('day', 14));
        expect(look_for('night', 14)).toEqual(look_for('night', 2));
        expect(look_for('clock', 12)).toEqual(daylight_at(12));
    });
});
