import { describe, expect, it } from 'vitest';
import { AWAKE_MS, IDLE_FRAME_MS, RenderGate, SPIN_FRAME_MS } from '../three/workshop/render_gate';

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

    it('a frame request draws exactly one frame and does not wake the gate', () => {
        let now = 0;
        const gate = new RenderGate(new EventTarget(), () => now);
        now += AWAKE_MS + 1;
        gate.should_draw(false);
        now += 16;
        expect(gate.should_draw(false)).toBe(false);
        gate.request_frame();
        now += 16;
        expect(gate.should_draw(false)).toBe(true);
        now += 16;
        expect(gate.should_draw(false)).toBe(false);
        gate.dispose();
    });

    it('draws a lone spinning fan at about 20 frames a second', () => {
        let now = 0;
        const gate = new RenderGate(new EventTarget(), () => now);
        now += AWAKE_MS + 1;
        let drawn = 0;
        for (let index = 0; index < 120; index += 1) { now += 16; if (gate.should_draw(false, true)) drawn += 1; }
        expect(drawn).toBeGreaterThanOrEqual(Math.floor((120 * 16) / (Math.ceil(SPIN_FRAME_MS / 16) * 16)) - 1);
        expect(drawn).toBeLessThan(45);
        gate.dispose();
    });

    it('a new visual revision wakes the gate once and an unchanged one does not', () => {
        let now = 0;
        const gate = new RenderGate(new EventTarget(), () => now, null, () => false);
        now += AWAKE_MS + 1;
        gate.should_draw(false);
        now += 16;
        expect(gate.should_draw(false)).toBe(false);
        gate.set_revision(1);
        now += 16;
        expect(gate.should_draw(false)).toBe(true);
        now += AWAKE_MS + 1;
        gate.should_draw(false);
        gate.set_revision(1);
        now += 16;
        expect(gate.should_draw(false)).toBe(false);
    });

    it('never draws in a hidden tab, and counts the frames it drew and skipped', () => {
        let now = 0;
        let is_hidden = true;
        const gate = new RenderGate(new EventTarget(), () => now, null, () => is_hidden);
        for (let index = 0; index < 5; index += 1) { now += 16; expect(gate.should_draw(true)).toBe(false); }
        expect(gate.counters.skipped_hidden).toBe(5);
        is_hidden = false;
        now += 16;
        expect(gate.should_draw(false)).toBe(true);
        expect(gate.counters.drawn).toBe(1);
    });
});
