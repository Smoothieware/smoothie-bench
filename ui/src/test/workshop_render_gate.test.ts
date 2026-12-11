import { describe, expect, it } from 'vitest';
import { AWAKE_MS, IDLE_FRAME_MS, RenderGate } from '../three/workshop/render_gate';

describe('workshop render gate', () => {
    it('draws every frame after an event and only a few when idle', () => {
        let now = 0;
        const target = new EventTarget();
        const gate = new RenderGate(target, () => now);
        const frames = (count: number, is_moving = false) => Array.from({ length: count }, () => { now += 16; return gate.should_draw(is_moving); }).filter(Boolean).length;
        expect(frames(10)).toBe(10);
        now += AWAKE_MS;
        gate.should_draw(false);
        expect(frames(62)).toBe(Math.floor((62 * 16) / (Math.ceil(IDLE_FRAME_MS / 16) * 16)));
        target.dispatchEvent(new Event('pointermove'));
        expect(frames(10)).toBe(10);
        now += AWAKE_MS;
        expect(frames(10, true)).toBe(10);
        gate.dispose();
        now += AWAKE_MS;
        target.dispatchEvent(new Event('pointermove'));
        gate.should_draw(false);
        expect(frames(2)).toBe(0);
    });
});
