import { describe, expect, it } from 'vitest';

import { DialGesture, type DialHost } from '../three/workshop/panel_dial_gesture';

function setup(percent: number | null = 100) {
    const calls = { commits: [] as [string, number, number][], shown: [] as unknown[], announced: [] as string[], released: 0, reads: 0, labels: [] as (string | null)[] };
    let now = 0;
    const host: DialHost = {
        now: () => now, fresh_percent: () => percent, request_read: () => { calls.reads += 1; },
        commit: (item, value, floor) => { calls.commits.push([item, value, floor]); },
        show: (_item, view) => { calls.shown.push(view); }, label: text => { calls.labels.push(text); },
        announce: text => { calls.announced.push(text); }, capture: () => {}, release: () => { calls.released += 1; },
    };
    return { gesture: new DialGesture(host), calls, advance: (ms: number) => { now += ms; } };
}
const at = (y: number, extra = {}) => ({ pointerId: 1, clientX: 10, clientY: y, shiftKey: false, ...extra });

describe('dial gesture', () => {
    it('drags up, commits once on release and keeps the confirmed index until the board agrees', () => {
        const { gesture, calls } = setup();
        expect(gesture.press('mill', at(300))).toBe(true);
        gesture.move(at(270));
        gesture.up({ pointerId: 1 });
        expect(calls.commits).toEqual([['mill', 110, 0]]);
        expect(calls.labels).toContain('110%');
        gesture.observe('mill', 110, 5);
        expect(calls.shown.at(-1)).toMatchObject({ confirmed: 110, requested: null, is_pending: false });
    });
    it('cannot be grabbed without a fresh reading, and asks for one instead', () => {
        const { gesture, calls } = setup(null);
        expect(gesture.press('mill', at(300))).toBe(false);
        expect(calls.reads).toBe(1);
        expect(gesture.step('mill', 5)).toBe(false);
    });
    it('writes nothing for a cancelled drag, and a stop invalidates before an eventual pointer up', () => {
        const { gesture, calls } = setup();
        gesture.press('mill', at(300));
        gesture.move(at(250));
        gesture.cancel();
        gesture.up({ pointerId: 1 });
        expect(calls.commits).toEqual([]);
        gesture.press('mill', at(300));
        gesture.move(at(250));
        gesture.invalidate_for_stop('mill');
        gesture.up({ pointerId: 1 });
        expect(calls.commits).toEqual([]);
    });
    it('coalesces wheel and key steps and sends one command after 180 ms', () => {
        const { gesture, calls, advance } = setup();
        gesture.step('mill', 5); advance(50); gesture.step('mill', 5);
        gesture.tick();
        expect(calls.commits).toEqual([]);
        advance(180); gesture.tick();
        expect(calls.commits).toEqual([['mill', 110, 0]]);
        gesture.tick();
        expect(calls.commits).toHaveLength(1);
    });
    it('announces an unconfirmed write once after two seconds and never resends it', () => {
        const { gesture, calls, advance } = setup();
        gesture.step('mill', 10); advance(200); gesture.tick();
        advance(2000); gesture.tick(); gesture.tick();
        expect(calls.announced).toEqual(['Feed change unconfirmed']);
        expect(calls.commits).toHaveLength(1);
    });
    it('retires a late acknowledgement before the next animation frame and ignores duplicate receipts', () => {
        const { gesture, calls, advance } = setup();
        gesture.step('mill', -15);
        gesture.enter('mill');
        gesture.opening('mill');
        advance(3000);
        gesture.tick();
        expect(calls.announced).toEqual([]);
        gesture.sent('mill');
        advance(2001);
        gesture.observe('mill', 85, 5);
        expect(gesture.state('mill').kind).toBe('unconfirmed');
        expect(calls.reads).toBe(1);
        gesture.observe('mill', 85, 6);
        gesture.observe('mill', 100, 4);
        expect(gesture.state('mill')).toEqual({ kind: 'idle', confirmed: 85 });
        expect(calls.commits).toHaveLength(1);
    });
    it('retires an opening socket on emergency stop', () => {
        const { gesture, calls, advance } = setup();
        gesture.step('mill', -5);
        gesture.enter('mill');
        gesture.opening('mill');
        gesture.invalidate_for_stop('mill');
        advance(9000);
        gesture.tick();
        expect(gesture.state('mill').kind).toBe('idle');
        expect(calls.reads).toBe(0);
    });
    it('refreshes an expired Home without writing until the player repeats it', () => {
        const { gesture, calls, advance } = setup(null);
        gesture.observe('mill', 105, 1);
        advance(2001);
        gesture.tick();
        expect(gesture.state('mill').confirmed).toBeNull();
        expect(gesture.reset('mill')).toBe(true);
        gesture.observe('mill', 105, 2);
        expect(calls.reads).toBe(1);
        expect(calls.commits).toHaveLength(0);
        gesture.reset('mill');
        gesture.enter('mill');
        expect(calls.commits).toEqual([['mill', 100, 2]]);
    });
    it('keeps two machines independent', () => {
        const { gesture, calls, advance } = setup();
        gesture.step('mill', 5); gesture.step('printer', -5);
        advance(200); gesture.tick();
        expect(calls.commits.map(([item, value]) => [item, value])).toEqual([['mill', 105], ['printer', 95]]);
    });
});
