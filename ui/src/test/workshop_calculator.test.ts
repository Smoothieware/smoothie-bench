import { describe, expect, it } from 'vitest';
import { calculate } from '../workshop/calculator';

describe('calculate', () => {
    it('follows precedence, brackets and powers', () => {
        expect(calculate('2 + 3 * 4')).toBe(14);
        expect(calculate('(2 + 3) * 4')).toBe(20);
        expect(calculate('2 ^ 3 ^ 2')).toBe(512);
        expect(calculate('-3 + 5')).toBe(2);
        expect(calculate('10 % 4')).toBe(2);
    });
    it('knows pi and degree trigonometry for tool angles', () => {
        expect(calculate('sin(30)')).toBeCloseTo(0.5, 10);
        expect(calculate('2 * pi')).toBeCloseTo(6.283185307, 8);
        expect(calculate('sqrt(16)')).toBe(4);
    });
    it('rounds away float noise', () => {
        expect(calculate('0.1 + 0.2')).toBe(0.3);
    });
    it('refuses nonsense in words instead of running anything', () => {
        expect(calculate('1 / 0')).toBe('Dividing by zero.');
        expect(calculate('(1 + 2')).toBe('A bracket is not closed.');
        expect(calculate('alert(1)')).toBe('"alert" is not understood.');
        expect(calculate('')).toBe('Type a sum.');
        expect(calculate('2 3')).toBe('"3" is not understood.');
    });
});
