import { describe, expect, it } from 'vitest';
import { EXAMPLE_MACROS, keypad_macro } from '../workshop/macros';

describe('macro keypad', () => {
    it('maps numeric keypad keys to macros in order and ignores typing', () => {
        expect(keypad_macro('Numpad2', 'BODY', EXAMPLE_MACROS)?.name).toBe('Lift 10 mm');
        expect(keypad_macro('Digit2', 'BODY', EXAMPLE_MACROS)).toBeNull();
        expect(keypad_macro('Numpad9', 'BODY', EXAMPLE_MACROS)).toBeNull();
        expect(keypad_macro('Numpad1', 'INPUT', EXAMPLE_MACROS)).toBeNull();
    });
});
