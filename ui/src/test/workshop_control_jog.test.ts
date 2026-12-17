import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defineComponent } from 'vue';
import { mount } from '@vue/test-utils';

import { ConsoleHistory, without_acknowledgements } from '../workshop/console_history';
import { STOP_JOG, home_axis_line, is_grbl_config } from '../workshop/control_commands';
import type { MachineState } from '../workshop/control_commands';
import { use_hold_jog } from '../workshop/use_hold_jog';
import { framed } from '../services/BoardControlService';

function jog_with(state: () => MachineState | null) {
    const sent: string[] = [];
    let api: ReturnType<typeof use_hold_jog> | null = null;
    const wrapper = mount(defineComponent({ setup() { api = use_hold_jog({ send: line => sent.push(line), step_mm: () => 1, feed: () => 600, machine_state: state }); return () => null; } }));
    return { sent, jog: api as unknown as ReturnType<typeof use_hold_jog>, wrapper };
}

describe('control jog', () => {
    beforeEach(() => { vi.useFakeTimers(); });
    afterEach(() => { vi.useRealTimers(); });
    it('steps on a short press and runs until release on a long one', () => {
        const { sent, jog, wrapper } = jog_with(() => 'idle');
        jog.press('X', 1);
        window.dispatchEvent(new Event('pointerup'));
        expect(sent).toEqual(['$J -r X1 F600']);
        jog.press('Y', -1);
        vi.advanceTimersByTime(400);
        window.dispatchEvent(new Event('pointerup'));
        expect(sent.slice(1)).toEqual(['$J -c Y-1 F600', STOP_JOG]);
        wrapper.unmount();
    });
    it('Script B: cancelling at 349 ms sends no step; losing focus after the timer sends one stop; a late pointerup does nothing', () => {
        const { sent, jog, wrapper } = jog_with(() => 'idle');
        jog.press('X', 1);
        vi.advanceTimersByTime(349);
        window.dispatchEvent(new Event('blur'));
        expect(sent).toEqual([]);
        jog.press('X', 1);
        vi.advanceTimersByTime(350);
        expect(sent.length).toBe(1);
        window.dispatchEvent(new Event('blur'));
        window.dispatchEvent(new Event('pointerup'));
        expect(sent.filter(line => line === STOP_JOG).length).toBe(1);
        expect(sent.length).toBe(2);
        wrapper.unmount();
    });
    it('Script B: unmounting during a hold (the linked machine removed) stops that job once and later events send nothing', () => {
        const { sent, jog, wrapper } = jog_with(() => 'idle');
        jog.press('Y', 1);
        vi.advanceTimersByTime(400);
        wrapper.unmount();
        window.dispatchEvent(new Event('pointerup'));
        expect(sent.filter(line => line === STOP_JOG).length).toBe(1);
        expect(sent.length).toBe(2);
    });
    it('never sends the stop character to a halted machine, which would unlock it', () => {
        let state: MachineState = 'idle';
        const { sent, jog, wrapper } = jog_with(() => state);
        jog.press('X', 1);
        vi.advanceTimersByTime(400);
        state = 'alarm';
        wrapper.unmount();
        expect(sent).toEqual(['$J -c X1 F600']);
    });
    it('picks the single-axis homing code from the grbl mode', () => {
        expect(is_grbl_config('[general]\ngrbl_mode = true\n[x]\n')).toBe(true);
        expect(is_grbl_config('[general]\ngrbl_mode = false\n[x]\ngrbl_mode = true')).toBe(false);
        expect(home_axis_line('X', true)).toBe('G28.2 X0');
        expect(home_axis_line('Z', false)).toBe('G28 Z0');
    });
    it('walks console history and hides acknowledgements', () => {
        const history = new ConsoleHistory();
        history.add('G0 X1');
        history.add('G0 X2');
        const typed = { text: 'G1 F', caret: 2 };
        const walk = (step: 1 | -1) => history.walk(step, typed)?.text;
        expect([walk(-1), walk(-1), walk(-1), walk(1)]).toEqual(['G0 X2', 'G0 X1', undefined, 'G0 X2']);
        expect(history.walk(1, { text: 'G0 X2', caret: 5 })).toEqual(typed);
        walk(-1);
        expect([history.leave(), history.leave()]).toEqual([typed, null]);
        expect(without_acknowledgements(['ok', '> G0', 'ok P:1', 'okay then'])).toEqual(['> G0', 'okay then']);
    });
});

describe('framing for the board', () => {
    it('sends realtime characters alone and lines with their newline', () => {
        expect(['?', '!', '~', '\x18', STOP_JOG].map(framed)).toEqual(['?', '!', '~', '\x18', '\x19']);
        expect(framed('G0 X1')).toBe('G0 X1\n');
        expect(framed('$X\n')).toBe('$X\n');
    });
});
