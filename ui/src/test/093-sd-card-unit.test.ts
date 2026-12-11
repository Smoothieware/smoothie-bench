// External
import { describe, expect, it } from 'vitest';

// Ours
import { breadcrumbs, encoded_path, inside } from '../format/sd_path';
import { is_sd_page } from '../services/SdCardService';

describe('card paths', () => {
    it('encodes names and keeps the folders', () => {
        expect(encoded_path('my files/part #1.gcode')).toBe('my%20files/part%20%231.gcode');
        expect(encoded_path('/a//b/')).toBe('a/b');
    });

    it('lists the way to a folder and joins names', () => {
        expect(breadcrumbs('a/b')).toEqual([{ name: 'a', path: 'a' }, { name: 'b', path: 'a/b' }]);
        expect(breadcrumbs('')).toEqual([]);
        expect(inside('', 'x')).toBe('x');
        expect(inside('a', 'x')).toBe('a/x');
    });

    it('refuses a listing that is not one', () => {
        expect(is_sd_page({ items: [{ name: 'a', path: 'a', kind: 'file', size_bytes: 1, modified_at: '2026-01-01T00:00:00Z' }] })).toBe(true);
        expect(is_sd_page({ items: [{ name: 'a' }] })).toBe(false);
    });
});
