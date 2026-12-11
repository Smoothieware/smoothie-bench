import { describe, expect, it } from 'vitest';

import { EXAMPLE_MACROS, load_macros, macro_lines, override_line, save_macros, temperature_line } from '../workshop/macros';

describe('control program extras', () => {
    it('keeps macros in storage and falls back to the examples', () => {
        const store = new Map<string, string>();
        const storage = { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => { store.set(key, value); } };
        expect(load_macros(storage)).toEqual(EXAMPLE_MACROS);
        save_macros(storage, [{ name: 'a', lines: 'G90\n\n M5 ' }]);
        expect(load_macros(storage).map(macro_lines)).toEqual([['G90', 'M5']]);
        expect(load_macros({ getItem: () => '{' })).toEqual(EXAMPLE_MACROS);
    });
    it('writes override and temperature commands', () => {
        expect(override_line(50)).toBe('M220 S50');
        expect(temperature_line('bed', 60.4)).toBe('M140 S60');
    });
});
