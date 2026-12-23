// External
import { afterEach, describe, expect, it, vi } from 'vitest';

// Ours
import type { LoopSpec } from '../sound/player';
import { room_mix, type RoomListener } from '../sound/room_mix';
import { RoomEffects } from '../workshop/room_effects';

const listener: RoomListener = { position: [0, 0, 0], right: [1, 0, 0] };

/** A two-branch voice with a known combined gain. */
function voice(id: string): LoopSpec {
    return { id, group: 'motors', hz: 120, wave: 'sine', gain: 0.06, hiss_hz: 600, hiss_gain: 0.02 };
}

describe('workshop machine sound', () => {
    afterEach(() => vi.useRealTimers());

    it('attenuates tone and hiss by half at 3.25 m and reverses pan on turning around', () => {
        const emitters = [{ id: 'mill', centre: [3.25, 0, 0] as const, loops: [voice('mill:motor')] }];
        const [front] = room_mix(listener, emitters, new Set());
        const [back] = room_mix({ ...listener, right: [-1, 0, 0] }, emitters, new Set());
        expect(front).toMatchObject({ gain: 0.03, hiss_gain: 0.01, pan: 0.85 });
        expect(back).toMatchObject({ gain: 0.03, hiss_gain: 0.01, pan: -0.85 });
    });

    it('allocates only twelve primary voices from twenty machines and caps total gain', () => {
        const emitters = Array.from({ length: 20 }, (_, i) => ({
            id: String(i),
            centre: [0, 0, 0] as const,
            loops: [voice(`${i}:motor`), voice(`${i}:fan`)],
        }));
        const loops = room_mix(listener, emitters, new Set());
        expect(loops).toHaveLength(12);
        expect(new Set(loops.map(loop => loop.id.split(':')[0])).size).toBe(12);
        expect(loops.reduce((sum, loop) => sum + loop.gain + loop.hiss_gain, 0)).toBeCloseTo(0.35);
    });

    it('retires the mix after two seconds without a reading and clears the deadline on exit', () => {
        vi.useFakeTimers();
        const publish = vi.fn();
        const expires_at = Date.now() + 2000;
        const effects = new RoomEffects({
            now: Date.now,
            publish,
            read: () => Date.now() < expires_at ? {
                listener, expires_at, emitters: [{ id: 'mill', centre: [0, 0, 0], loops: [voice('mill:motor')] }],
            } : null,
        });
        effects.update();
        expect(publish.mock.calls[0]?.[0]).toHaveLength(1);
        vi.advanceTimersByTime(2000);
        expect(publish).toHaveBeenLastCalledWith([]);
        effects.clear();
        expect(vi.getTimerCount()).toBe(0);
    });
});
