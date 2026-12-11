import { afterEach, describe, expect, it, vi } from 'vitest';
import { SoundPlayer, load_volumes, save_volumes } from '../workshop/sound';
import type { AudioLike } from '../workshop/sound';

function recorder(gains: number[]): AudioLike {
    const ramp = { exponentialRampToValueAtTime: () => undefined };
    return {
        currentTime: 0, destination: null,
        createOscillator: () => ({ type: 'sine', frequency: { setValueAtTime: () => undefined, ...ramp }, connect: () => undefined, start: () => undefined, stop: () => undefined }),
        createGain: () => ({ gain: { setValueAtTime: (value: number) => { gains.push(value); }, ...ramp }, connect: () => undefined }),
    };
}

describe('sound volumes', () => {
    afterEach(() => { vi.unstubAllGlobals(); });
    it('scales a group and silences it at zero without touching the others', () => {
        const stored = new Map<string, string>();
        vi.stubGlobal('localStorage', { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => { stored.set(key, value); } });
        save_volumes({ ...load_volumes(), shop: 0, handling: 0.5 });
        const gains: number[] = [];
        const player = new SoundPlayer(() => recorder(gains));
        expect(player.play('order')).toBe(false);
        expect(player.play('drop')).toBe(true);
        expect(gains).toEqual([0.09]);
        expect(player.play('refuse')).toBe(true);
        expect(gains[1]).toBeCloseTo(0.08, 6);
    });
});
