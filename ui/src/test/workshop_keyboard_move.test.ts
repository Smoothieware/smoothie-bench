import { describe, expect, it } from 'vitest';

import type { Location } from '@shared-types/generated';
import { can_nudge, nudged } from '../workshop/keyboard_move';

const surface: Location = { surface: { slot: 'slot_1', x_mm: 100, y_mm: 100, yaw_deg: 0, stacked_on: null } };
const wall = { wall: { slot: 'slot_1', column: 0, row: 3, hanger: 'hook' } } as unknown as Location;

describe('keyboard move', () => {
    it('steps 10 mm, or 1 mm with Shift, with Up meaning away from the front edge', () => {
        expect(nudged(surface, 'ArrowUp', false)).toMatchObject({ surface: { y_mm: 110 } });
        expect(nudged(surface, 'ArrowLeft', true)).toMatchObject({ surface: { x_mm: 99 } });
    });
    it('moves one pegboard hole and stays on the board', () => {
        expect(nudged(wall, 'ArrowUp', false)).toMatchObject({ wall: { row: 2 } });
        expect(nudged(wall, 'ArrowLeft', false)).toMatchObject({ wall: { column: 0 } });
    });
    it('ignores other keys and fixed places', () => {
        expect(nudged(surface, 'a', false)).toBeNull();
        expect(can_nudge('trash')).toBe(false);
    });
});
