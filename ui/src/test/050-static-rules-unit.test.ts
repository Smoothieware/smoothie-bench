// External
import { describe, expect, it } from 'vitest';

/** Every source file of the UI (raw text), keyed by path relative to this folder. */
const sources = import.meta.glob(['../**/*.ts', '../**/*.vue', '!./**'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

describe('static UI rules', () => {
    it('should find the sources', () => {
        expect(Object.keys(sources).length).toBeGreaterThan(15);
    });

    it('should call fetch and WebSocket only in services and the bootstrap', () => {
        const offenders = Object.entries(sources)
            .filter(([path]) => !path.startsWith('../services/') && path !== '../main.ts')
            .filter(([, text]) => /\bfetch\(|new WebSocket\(/.test(text))
            .map(([path]) => path);
        expect(offenders).toEqual([]);
    });

    it('should use no PrimeIcons, no @ts-nocheck and keep files under 600 lines', () => {
        for (const [path, text] of Object.entries(sources)) {
            expect(text, path).not.toMatch(/pi pi-|primeicons|@ts-nocheck/);
            expect(text.split('\n').length, path).toBeLessThanOrEqual(600);
        }
    });

    it('should not import Vue in the Three.js scene code', () => {
        for (const [path, text] of Object.entries(sources)) {
            if (path.startsWith('../three/')) {
                expect(text, path).not.toMatch(/from 'vue'|\.vue'/);
            }
        }
    });
});
