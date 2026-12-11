import { describe, expect, it } from 'vitest';

import { nudge_command, step_of_key } from '../workshop/placement';

describe('placement on a work area', () => {
    it('sends a shift or a turn as a step', () => {
        expect(nudge_command('s', { kind: 'shift', x_mm: 10, y_mm: -1 })).toEqual({ nudge_on_table: { item_id: 's', step: { shift_x_mm: 10, shift_y_mm: -1, turn_deg: 0 } } });
        expect(nudge_command('s', { kind: 'turn', deg: 90 })).toEqual({ nudge_on_table: { item_id: 's', step: { shift_x_mm: 0, shift_y_mm: 0, turn_deg: 90 } } });
    });
    it('reads arrows and R', () => {
        expect(step_of_key({ key: 'ArrowUp', shiftKey: true, ctrlKey: false })).toEqual({ kind: 'shift', x_mm: 0, y_mm: 0.1 });
        expect(step_of_key({ key: 'R', shiftKey: true, ctrlKey: false })).toEqual({ kind: 'turn', deg: 1 });
        expect(step_of_key({ key: 'Tab', shiftKey: false, ctrlKey: false })).toBeNull();
    });
});
