import { describe, expect, it } from 'vitest';
import { CUES, SoundPlayer } from '../workshop/sound';
import type { AudioLike } from '../workshop/sound';

function recorder(): { audio: AudioLike; starts: number[] } {
    const starts: number[] = [];
    const param = { setValueAtTime: () => undefined, exponentialRampToValueAtTime: () => undefined };
    const audio: AudioLike = {
        currentTime: 1, destination: {},
        createOscillator: () => ({ type: 'sine', frequency: param, connect: () => undefined, start: (at: number) => { starts.push(at); }, stop: () => undefined }),
        createGain: () => ({ gain: param, connect: () => undefined }),
    };
    return { audio, starts };
}

describe('SoundPlayer', () => {
    it('schedules one oscillator per tone, offset from now', () => {
        const { audio, starts } = recorder();
        const player = new SoundPlayer(() => audio);
        expect(player.play('refuse')).toBe(true);
        expect(starts).toEqual(CUES.refuse.map(tone => 1 + tone.at));
    });
    it('is silent when disabled and when there is no audio', () => {
        const { audio, starts } = recorder();
        expect(new SoundPlayer(() => audio, false).play('drop')).toBe(false);
        expect(starts).toEqual([]);
        expect(new SoundPlayer(() => null).play('drop')).toBe(false);
    });
    it('keeps every tone short and quiet', () => {
        for (const tones of Object.values(CUES)) for (const tone of tones) { expect(tone.length).toBeLessThanOrEqual(0.4); expect(tone.gain).toBeLessThanOrEqual(0.2); }
    });
});
