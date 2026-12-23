import { describe, expect, it } from 'vitest';

import * as dial from '../workshop/override_dial';

const idle = (confirmed: number | null): dial.DialState => ({ kind: 'idle', confirmed });

function edited(percent: number) {
    const pressed = dial.press(idle(100), { pointer_id: 1, y: 300, serial: 1, now_ms: 0 }).state;
    return dial.drag(pressed, { pointer_id: 1, y: 300 - (percent - 100) * 3, is_fine: false, now_ms: 10 }).state;
}

describe('feed dial', () => {
    it('drags 3 pixels per point upwards and latches near 100', () => {
        expect(dial.shown_percent(edited(110))).toBe(110);
        const pressed = dial.press(idle(100), { pointer_id: 1, y: 300, serial: 1, now_ms: 0 }).state;
        expect(dial.shown_percent(dial.drag(pressed, { pointer_id: 1, y: 296, is_fine: false, now_ms: 1 }).state)).toBe(100);
    });
    it('uses 12 pixels per point with Shift and rebases on the change', () => {
        let state = dial.press(idle(100), { pointer_id: 1, y: 300, serial: 1, now_ms: 0 }).state;
        state = dial.drag(state, { pointer_id: 1, y: 270, is_fine: false, now_ms: 1 }).state;
        expect(dial.shown_percent(state)).toBe(110);
        state = dial.drag(state, { pointer_id: 1, y: 270, is_fine: true, now_ms: 2 }).state;
        expect(dial.shown_percent(state)).toBe(110);
        state = dial.drag(state, { pointer_id: 1, y: 258, is_fine: true, now_ms: 3 }).state;
        expect(dial.shown_percent(state)).toBe(111);
    });
    it('clamps to 10…200 and refuses to edit outside that range', () => {
        expect(dial.shown_percent(edited(500))).toBe(200);
        expect(dial.press(idle(250), { pointer_id: 1, y: 0, serial: 1, now_ms: 0 }).state.kind).toBe('idle');
        expect(dial.dial_label(250)).toBe('250% · above dial range');
    });
    it('sends exactly one M220 for a committed change and none for an identical value', () => {
        const step = dial.commit(edited(110), { now_ms: 100, last_sequence: 78 });
        expect(step.effects.filter(effect => effect.type === 'send')).toEqual([{ type: 'send', percent: 110, serial: 1, floor_sequence: 78 }]);
        expect(dial.feed_command(110)).toBe('M220 S110');
        const same = dial.commit(dial.press(idle(100), { pointer_id: 1, y: 0, serial: 2, now_ms: 0 }).state, { now_ms: 5, last_sequence: 1 });
        expect(same.effects).toEqual([]);
    });
    it('writes nothing for cancelled edits', () => {
        const cancelled = dial.cancel(edited(150));
        expect(cancelled.state).toEqual(idle(100));
        expect(dial.commit(cancelled.state, { now_ms: 1, last_sequence: 1 }).effects).toEqual([]);
        expect(dial.invalidate_for_stop(edited(150)).state).toEqual(idle(100));
    });
    it('follows the plan timing example', () => {
        let state = edited(110);
        state = dial.observe_status(state, { percent: 100, sequence: 78, now_ms: 50 }).state;
        expect(state.kind).toBe('editing');
        const sent = dial.commit(state, { now_ms: 100, last_sequence: 78 });
        state = sent.state;
        // A queued reply from before the write cannot confirm.
        expect(dial.observe_status(state, { percent: 110, sequence: 78, now_ms: 150 }).state.kind).toBe('pending');
        // The acknowledgement alone does not confirm; the matching newer status does.
        expect(dial.observe_status(state, { percent: 110, sequence: 79, now_ms: 410 }).state).toEqual(idle(110));
        // An older response arriving afterwards cannot move the marker back.
        const confirmed = idle(110);
        expect(dial.observe_status(confirmed, { percent: 110, sequence: 79, now_ms: 420 }).state).toEqual(idle(110));
    });
    it('announces uncertainty once after two seconds, never resends, and accepts a later fresh status read-only', () => {
        const pending = dial.commit(edited(110), { now_ms: 100, last_sequence: 78 }).state;
        expect(dial.tick(pending, 100 + dial.CONFIRM_DEADLINE_MS - 1).effects).toEqual([]);
        const late = dial.tick(pending, 100 + dial.CONFIRM_DEADLINE_MS);
        expect(late.effects).toEqual([{ type: 'announce', text: 'Feed change unconfirmed' }, { type: 'request_status' }]);
        expect(late.effects.some(effect => effect.type === 'send')).toBe(false);
        expect(dial.tick(late.state, 99999).effects).toEqual([]);
        expect(dial.observe_status(late.state, { percent: 100, sequence: 90, now_ms: 5000 }).state).toEqual(idle(100));
    });
    it('cancels an edit when another controller changes the factor and ignores other pointers', () => {
        expect(dial.observe_status(edited(120), { percent: 70, sequence: 80, now_ms: 1 }).state).toEqual(idle(100));
        const state = edited(120);
        expect(dial.drag(state, { pointer_id: 9, y: 0, is_fine: false, now_ms: 1 }).state).toEqual(state);
    });
    it('steps by wheel and keys, coalescing into one commit', () => {
        let state = dial.step(idle(100), { delta_points: dial.WHEEL_POINTS, serial: 1, now_ms: 0 }).state;
        state = dial.step(state, { delta_points: dial.WHEEL_POINTS, serial: 2, now_ms: 50 }).state;
        expect(dial.shown_percent(state)).toBe(110);
        expect(dial.is_burst_done(state, 100)).toBe(false);
        expect(dial.is_burst_done(state, 50 + dial.BURST_QUIET_MS)).toBe(true);
        expect(dial.reset_to_reference(state, { serial: 3, now_ms: 300 }).state).toMatchObject({ kind: 'editing', proposed: 100 });
    });
});

describe('synthetic independent spindle adapter', () => {
    it('uses the declared range and a post-write reading, with no fallback on generic boards', () => {
        const fixture = { board_id: 'fixture', min_percent: 60, max_percent: 125, read_percent: () => 100,
            write_percent: (percent: number) => 'fixture-only ' + percent };
        const input = { board_id: 'fixture', percent: 160, now_ms: 10, last_sequence: 4, serial: 1 };
        for (const board_id of ['spindle', 'laser', 'extruder']) {
            expect(dial.spindle_change(null, { ...input, board_id })).toBeNull();
            expect(dial.spindle_change(fixture, { ...input, board_id })).toBeNull();
        }
        const change = dial.spindle_change(fixture, input);
        expect(change?.command).toBe('fixture-only 125');
        if (!change) throw new Error('fixture adapter refused');
        expect(dial.observe_status(change.step.state, { percent: 125, sequence: 5, now_ms: 30 }).state).toEqual(idle(125));
        expect(dial.spindle_change(fixture, { ...input, percent: 50 })?.command).toBe('fixture-only 60');
    });
});
