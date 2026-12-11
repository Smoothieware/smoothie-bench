import { describe, expect, it } from 'vitest';
import { remaining_label } from '../workshop/remaining_label';
import type { ShopEntry } from '@shared-types/generated';

describe('remaining label', () => {
    it('should count applications for glue and metres for filament', () => {
        expect(remaining_label({ tags: ['glue'] } as ShopEntry, 19)).toBe('Applications left: 19');
        expect(remaining_label({ tags: ['pla'] } as ShopEntry, 1500)).toBe('Filament left: 1.50 m');
    });
});
