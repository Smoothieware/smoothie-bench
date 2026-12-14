import { describe, expect, it } from 'vitest';

import { DEFAULT_LOOK, pile_match, same_look, sane_look, with_saved_look } from '../workshop/plate_style';

describe('bench plate styles', () => {
    it('replaces unknown ids by the default look', () => {
        expect(sane_look({ panel_id: 'nope', stencil_id: 'block', pen_id: 7 })).toEqual({ ...DEFAULT_LOOK, stencil_id: 'block' });
        expect(sane_look(null)).toEqual(DEFAULT_LOOK);
    });

    it('finds a plain blank panel on the pile without saving anything', () => {
        expect(pile_match({ ...DEFAULT_LOOK, panel_id: 'birch' }, [])).toBe('blank:birch');
        expect(with_saved_look([], { ...DEFAULT_LOOK, panel_id: 'birch' })).toEqual([]);
    });

    it('puts an edited look on the pile once, for other benches to reuse', () => {
        const look = { panel_id: 'steel', stencil_id: 'type', pen_id: 'red' };
        const once = with_saved_look([], look);
        expect(once).toHaveLength(1);
        expect(same_look(once[0]!, look)).toBe(true);
        expect(pile_match(look, once)).toBe(once[0]!.id);
        expect(with_saved_look(once, look)).toHaveLength(1);
        const two = with_saved_look(once, { ...look, pen_id: 'gold' });
        expect(new Set(two.map(style => style.id)).size).toBe(2);
    });
});
