import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('vue', async importOriginal => ({ ...(await importOriginal<typeof import('vue')>()), onBeforeUnmount: () => {} }));
vi.mock('../sound', () => ({ bench_sound: { play: () => {} } }));

import { use_hold_jog } from '../workshop/use_hold_jog';

describe('hold jog', () => {
    afterEach(() => { vi.useRealTimers(); });

    it('stops a running jog when the link is lost, and sends the stop once', () => {
        vi.useFakeTimers();
        const sent: string[] = [];
        let enabled = true;
        const jog = use_hold_jog({ send: line => sent.push(line), step_mm: () => 1, feed: () => 600, enabled: () => enabled, machine_state: () => 'run' });
        jog.press('X', 1);
        vi.advanceTimersByTime(400);
        expect(jog.is_running.value).toBe(true);
        const started = sent.length;
        enabled = false;
        vi.advanceTimersByTime(150);
        expect(jog.is_running.value).toBe(false);
        expect(jog.held.value).toBeNull();
        expect(sent.length).toBe(started + 1);
        vi.advanceTimersByTime(1000);
        expect(sent.length).toBe(started + 1);
    });

    it('does not move at all when the link is lost before the hold threshold', () => {
        vi.useFakeTimers();
        const sent: string[] = [];
        let enabled = true;
        const jog = use_hold_jog({ send: line => sent.push(line), step_mm: () => 1, feed: () => 600, enabled: () => enabled, machine_state: () => 'idle' });
        jog.press('Y', -1);
        enabled = false;
        vi.advanceTimersByTime(500);
        expect(sent).toEqual([]);
        expect(jog.held.value).toBeNull();
    });
});
