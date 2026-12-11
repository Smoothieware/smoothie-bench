import { describe, expect, it } from 'vitest';

import { corner_routine, edge_routine, select_line, z_plate_routine, zero_line } from '../workshop/probe_routines';

const SETUP = { travel_mm: 20, feed_mm_min: 50, retract_mm: 3, offset_mm: 1.5, system: 55 };

describe('probe routines', () => {
    it('maps coordinate systems to G10 P numbers', () => {
        expect(select_line(55)).toBe('G55');
        expect(zero_line(54, 'X0')).toBe('G10 L20 P1 X0');
        expect(zero_line(59, 'Z0')).toBe('G10 L20 P6 Z0');
    });
    it('probes Z on a plate and lifts', () => {
        expect(z_plate_routine(SETUP)).toEqual(['G91', 'G38.2 Z-20 F50', 'G90', 'G10 L20 P2 Z1.5', 'G91', 'G0 Z3', 'G90']);
    });
    it('sets the tool centre one radius short of the stock face', () => {
        expect(edge_routine(SETUP, 'X', 1)[3]).toBe('G10 L20 P2 X-1.5');
        expect(edge_routine(SETUP, 'Y', -1)[3]).toBe('G10 L20 P2 Y1.5');
        const corner = corner_routine(SETUP);
        // Beside the X face first, then back out and across, so that the Y probe has the stock ahead of it.
        expect(corner.slice(0, 2)).toEqual(['G91', 'G0 Y10']);
        expect(corner.slice(9, 13)).toEqual(['G91', 'G0 Y-10', 'G90', 'G0 X10']);
    });
});
