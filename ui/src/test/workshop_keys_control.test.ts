// External
import { describe, expect, it } from 'vitest';

// Ours
import { belongs_to_control } from '../workshop/keyboard';

describe('workshop keys', () => {
    it('should leave Enter to a focused button and arrows to a list', () => {
        const button = document.createElement('button');
        const list = document.createElement('select');
        expect(belongs_to_control('Enter', button)).toBe(true);
        expect(belongs_to_control('n', button)).toBe(false);
        expect(belongs_to_control('ArrowLeft', list)).toBe(true);
        expect(belongs_to_control('Enter', document.body)).toBe(false);
    });
});
