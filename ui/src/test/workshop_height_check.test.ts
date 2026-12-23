import { describe, expect, it } from 'vitest';
import { height_sentence, tops_under } from '../workshop/height_check';
import { spindle_load } from '../workshop/machine_work';

describe('height check', () => {
    it('walks the paper method on a bed and on stock', () => {
        expect(height_sentence({ tip_z: 5, stock_top: null, focus_mm: null })).toContain('slides freely');
        expect(height_sentence({ tip_z: 0.1, stock_top: null, focus_mm: null })).toContain('This is zero');
        expect(height_sentence({ tip_z: 10.01, stock_top: 10, focus_mm: null })).toContain('pinched');
        expect(height_sentence({ tip_z: 9, stock_top: 10, focus_mm: null })).toContain('1.00 mm below the top of the uncut stock');
    });
    it('says which way to move a laser', () => {
        expect(height_sentence({ tip_z: 23, stock_top: 3, focus_mm: 20 })).toContain('In focus');
        expect(height_sentence({ tip_z: 33, stock_top: 3, focus_mm: 20 })).toContain('10.00 mm smaller');
        expect(height_sentence({ tip_z: 8, stock_top: 3, focus_mm: 20 })).toContain('15.00 mm larger');
    });
});

describe('stock under the tool', () => {
    it('offsets the bounds by the stock origin', () => {
        const piece = { origin_in_machine_mm: [100, -200, 0], bounds_min_mm: [0, 0, 0], bounds_max_mm: [100, 100, 20] } as const;
        const pieces = [{ origin_in_machine_mm: [...piece.origin_in_machine_mm], bounds_min_mm: [...piece.bounds_min_mm], bounds_max_mm: [...piece.bounds_max_mm] }] as Parameters<typeof tops_under>[0];
        expect(tops_under(pieces, 150, -150)).toEqual([20]);
        expect(tops_under(pieces, 50, 50)).toEqual([]);
    });
});

describe('spindle', () => {
    it('names the tool post on a lathe, including after releasing a cutter', () => {
        expect(spindle_load(null, true).note).toContain('tool post');
        const cutter = spindle_load({ name: 'Threading insert', entry: { sim_tool: 'turn_thread' } as never }, true);
        expect(cutter.tool_id).toBe('turn_thread');
        expect(cutter.note).toContain('tool post');
    });
    it('holds the modelled tool, or nothing with a reason', () => {
        expect(spindle_load(null)).toEqual({ tool_id: null, note: expect.stringContaining('empty') });
        expect(spindle_load({ name: '1 mm flat end mill', entry: undefined }).note).toContain('no model');
        expect(spindle_load({ name: '3 mm end mill', entry: { sim_tool: 'endmill_3mm_2f' } as never }).tool_id).toBe('endmill_3mm_2f');
    });
});
