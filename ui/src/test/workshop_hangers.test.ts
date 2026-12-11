import { describe, expect, it } from 'vitest';
import { build_hanger, hanger_for } from '../three/workshop/hanger_visual';

describe('wall hangers', () => {
    it('picks a hanger from what is hung', () => {
        expect(hanger_for({ kind: 'consumable', tags: ['filament'] } as never)).toBe('spool_peg');
        expect(hanger_for({ kind: 'consumable', tags: ['glue'] } as never)).toBe('bin');
        expect(hanger_for({ kind: 'tool', tags: ['caliper'] } as never)).toBe('tool_clip');
        expect(hanger_for({ kind: 'stock', tags: [] } as never)).toBe('hook');
    });
    it('draws one named mesh group for every hanger kind', () => {
        for (const kind of ['hook', 'double_hook', 'shelf_bracket', 'tool_clip', 'bin', 'spool_peg', 'magnetic_strip', 'cable_loop'] as const) {
            const group = build_hanger(kind, 0.1, 0.02);
            expect(group.name).toBe('hanger');
            expect(group.children.length).toBeGreaterThan(0);
        }
    });
});
