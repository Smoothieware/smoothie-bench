import { afterEach, describe, expect, it, vi } from 'vitest';
import { SoundPlayer } from '../sound/player';
import { load_volumes, save_volumes } from '../sound/preferences';
import { recording_audio } from './sound_recorder';

describe('sound volumes', () => {
    afterEach(() => { vi.unstubAllGlobals(); });
    it('scales a group and silences it at zero without touching the others', () => {
        const stored = new Map<string, string>();
        vi.stubGlobal('localStorage', { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => { stored.set(key, value); } });
        save_volumes({ ...load_volumes(), shop: 0, handling: 0.5 });
        const { audio, gains } = recording_audio();
        const player = new SoundPlayer(() => audio);
        expect(player.play('basket')).toBe(false);
        expect(player.play('pin')).toBe(true);
        expect(gains[0]).toBeCloseTo(0.07, 6);
    });
});
