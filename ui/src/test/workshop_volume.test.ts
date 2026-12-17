import { afterEach, describe, expect, it, vi } from 'vitest';
import { CUES, SOUND_GROUPS } from '../sound/cues';
import type { SoundGroup } from '../sound/cues';
import { LOOP_SAMPLES } from '../sound/machine_sounds';
import { SoundPlayer } from '../sound/player';
import type { LoopSpec } from '../sound/player';
import { load_volumes, save_volumes } from '../sound/preferences';
import { recording_audio } from './sound_recorder';

/** A browser storage holding these volumes. */
function store_volumes(saved: Record<string, number>): void {
    const stored = new Map([['workshop.volumes', JSON.stringify(saved)]]);
    vi.stubGlobal('localStorage', { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => { stored.set(key, value); } });
}
const steady = (id: string, group: SoundGroup): LoopSpec => ({ id, group, hz: 100, wave: 'sine', gain: 0.1, hiss_hz: null, hiss_gain: 0 });

describe('sound volumes', () => {
    afterEach(() => { vi.unstubAllGlobals(); });
    it('turns the motors down without touching the spindle, and all of them with the overall volume', () => {
        store_volumes({ motors: 0.5, master: 0.5 });
        const { audio, targets } = recording_audio();
        new SoundPlayer(() => audio).set_loops([steady('motor', 'motors'), steady('spindle', 'tools')]);
        expect(targets.map(([value]) => value)).toEqual([0.025, 0.05]);
    });
    it('plays nothing of a group at zero', () => {
        store_volumes({ motors: 0 });
        const { audio, starts } = recording_audio();
        const player = new SoundPlayer(() => audio);
        player.set_loops([steady('motor', 'motors'), steady('spindle', 'tools')]);
        player.sample([steady('sample', 'motors')]);
        expect(starts).toHaveLength(1);
    });
    it('samples a continuous sound without stopping the machines', () => {
        const { audio, starts, stops } = recording_audio();
        const player = new SoundPlayer(() => audio);
        player.set_loops([steady('motor', 'motors')]);
        player.sample([steady('sample', 'motors')]);
        expect(starts).toHaveLength(2);
        expect(stops).toHaveLength(1);
    });
    it('gives every slider something to play', () => {
        const cued = new Set(Object.values(CUES).map(cue => cue.group));
        for (const group of Object.keys(SOUND_GROUPS) as SoundGroup[]) expect(cued.has(group) || (LOOP_SAMPLES[group]?.length ?? 0) > 0, group).toBe(true);
    });
    it('keeps the volume once saved for all running machines', () => {
        store_volumes({ running: 0.4, fans: 0.9, shop: 5 });
        expect(load_volumes()).toMatchObject({ motors: 0.4, tools: 0.4, impacts: 0.4, fans: 0.9, shop: 2, handling: 1, master: 1 });
    });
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
