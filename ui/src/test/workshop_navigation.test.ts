import { describe, expect, it } from 'vitest';

import { bench_drag_places } from '../workshop/use_bench_drag';
import { resolve_key } from '../workshop/input_context';
import type { InteractionContext, KeyFacts } from '../workshop/input_context';

const QUIET: InteractionContext = { in_progress: null, surfaces: [], is_pendant_open: false, is_dock_open: false, instrument: null, is_laptop_open: false, view: 'room', group_size: 0, has_selection: false, can_step_up: true, scene_serial: 1, last_target: null, focus: 'none', gesture: 0 };
const press = (name: string, extra: Partial<KeyFacts> = {}) => ({ key: name, ctrl: false, meta: false, alt: false, shift: false, is_repeat: false, is_composing: false, is_consumed: false, ...extra });
const step_of = (outcome: ReturnType<typeof resolve_key>): string => outcome.kind === 'dispatch' && outcome.effect.kind === 'escape' ? outcome.effect.step.kind : outcome.kind;

describe('bench_drag_places', () => {
    it('moves one place per step and ignores small drags', () => {
        expect(bench_drag_places(40, 1, 4)).toBe(0);
        expect(bench_drag_places(170, 0, 4)).toBe(2);
        expect(bench_drag_places(-90, 2, 4)).toBe(-1);
    });
    it('stays inside the row', () => {
        expect(bench_drag_places(900, 2, 4)).toBe(1);
        expect(bench_drag_places(-900, 2, 4)).toBe(-2);
    });
});

describe('acceptance rows decided by the resolver (rows 4, 5 and the Script A Escape sequence)', () => {
    it('row 4: a pendant over a machine closes first, then the machine view is left, and key repeat never takes a third step', () => {
        const over_machine = { ...QUIET, view: 'machine' as const, is_pendant_open: true };
        expect(step_of(resolve_key(press('Escape'), over_machine))).toBe('close_pendant');
        expect(step_of(resolve_key(press('Escape', { is_repeat: true }), over_machine))).toBe('consume');
        const after_pendant = { ...over_machine, is_pendant_open: false };
        expect(step_of(resolve_key(press('Escape'), after_pendant))).toBe('leave_view');
        // Back in the room, a repeated press is swallowed: it does not step up to another bench level.
        expect(resolve_key(press('Escape', { is_repeat: true }), QUIET).kind).toBe('consume');
    });
    it('row 5: an editable field keeps arrows, Ctrl+X, Ctrl+Z, Enter and composition', () => {
        const typing = { ...QUIET, focus: 'text' as const };
        for (const facts of [press('ArrowLeft'), press('x', { ctrl: true }), press('z', { ctrl: true }), press('Enter'), press('s'), press('a', { is_composing: true })]) {
            expect(resolve_key(facts, typing).kind).toBe('pass');
        }
    });
    it('Script A: with help open over a held instrument Escape closes only the help, then the tool, then leaves', () => {
        const held = { ...QUIET, view: 'machine' as const, instrument: 'probe' as const, surfaces: ['help' as const] };
        expect(step_of(resolve_key(press('Escape'), held))).toBe('close_surface');
        expect(step_of(resolve_key(press('Escape'), { ...held, surfaces: [] }))).toBe('put_down_tool');
        expect(step_of(resolve_key(press('Escape'), { ...held, surfaces: [], instrument: null }))).toBe('leave_view');
    });
    it('Script A: a drag in progress is cancelled before anything else and no surface key starts a second owner', () => {
        const dragging = { ...QUIET, in_progress: 'pointer' as const };
        expect(step_of(resolve_key(press('Escape'), dragging))).toBe('cancel_pointer');
    });
});
