import { describe, expect, it } from 'vitest';
import { thermometer_sentence } from '../workshop/machine_instruments';

describe('IR thermometer', () => {
    it('reads the simulator values and says when there are none', () => {
        expect(thermometer_sentence([{ hotend_c: 24.96, bed_c: null }])).toBe('IR thermometer: hot end 25.0 °C, bed no reading.');
        expect(thermometer_sentence([])).toContain('nothing hot');
    });
});
