import { describe, expect, it } from 'vitest';
import { COMPUTER_APPS, embed_url, visible_apps } from '../workshop/computer_apps';

describe('computer apps', () => {
    it('has unique ids', () => { expect(new Set(COMPUTER_APPS.map(app => app.id)).size).toBe(COMPUTER_APPS.length); });
    it('hides machine apps before a machine is ordered', () => {
        expect(visible_apps(false).some(app => app.id === 'control')).toBe(false);
        expect(visible_apps(true).some(app => app.id === 'control')).toBe(true);
    });
    it('adds the embed flag', () => {
        expect(embed_url('/boards')).toBe('/boards?embed=1');
        expect(embed_url('/a?x=1')).toBe('/a?x=1&embed=1');
    });
});
