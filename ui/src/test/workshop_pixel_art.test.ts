import { describe, expect, it } from 'vitest';
import { APP_ICONS, BENCH_LOGO, GLYPHS, app_icon } from '../workshop/pixel_art/desktop_icons';
import { sprite_problems, sprite_runs, sprite_size } from '../workshop/pixel_art/sprite';
import { COMPUTER_APPS } from '../workshop/computer_apps';

describe('desktop pixel art', () => {
    it('draws every icon on a well-formed 16 x 16 grid', () => {
        for (const [id, sprite] of Object.entries({ ...APP_ICONS, logo: BENCH_LOGO })) {
            expect(sprite_problems(sprite), id).toEqual([]);
            expect(sprite_size(sprite), id).toEqual({ width: 16, height: 16 });
        }
    });
    it('draws every glyph on an 8 x 8 grid', () => {
        for (const [id, sprite] of Object.entries(GLYPHS)) {
            expect(sprite_problems(sprite), id).toEqual([]);
            expect(sprite_size(sprite), id).toEqual({ width: 8, height: 8 });
        }
    });
    it('gives every desktop app its own icon', () => {
        for (const app of COMPUTER_APPS) expect(APP_ICONS[app.id], app.id).toBeDefined();
        expect(app_icon('unknown')).toBe(APP_ICONS.notes);
    });
    it('merges same-colour neighbours into runs and skips transparency', () => {
        const runs = sprite_runs({ rows: ['.aab', 'bb..'], palette: { a: '#111', b: '#222' } });
        expect(runs).toEqual([
            { x: 1, y: 0, width: 2, color: '#111' },
            { x: 3, y: 0, width: 1, color: '#222' },
            { x: 0, y: 1, width: 2, color: '#222' },
        ]);
    });
    it('reports uneven rows and unknown colours', () => {
        expect(sprite_problems({ rows: ['ab', 'a'], palette: { a: '#111' } })).toEqual(["row 0 uses unknown colour 'b'", 'row 1 has 1 pixels, expected 2']);
    });
});
