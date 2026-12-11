import { describe, expect, it } from 'vitest';
import { held_text, is_pace_view } from '../workshop/held_simulation';

describe('held simulation', () => {
    it('says nothing while the simulation runs or is locked to a probe', () => {
        expect(held_text(null)).toBeNull();
        expect(held_text({ state: 'running', primary_cause: null })).toBeNull();
        expect(held_text({ state: 'lockstep', primary_cause: 'probe_pending' })).toBeNull();
    });
    it('names the cause and never calls the board lost', () => {
        const text = held_text({ state: 'held', primary_cause: 'simulation_lag' }) ?? '';
        expect(text).toContain('cannot keep up');
        expect(text).toContain('not lost');
        expect(held_text({ state: 'held', primary_cause: null })).toContain('catching up');
        expect(held_text({ state: 'held', primary_cause: 'new_cause' })).toContain('new_cause');
    });
    it('reads the pace answer of the API', () => {
        expect(is_pace_view({ state: 'held', primary_cause: null, causes: [] })).toBe(true);
        expect(is_pace_view({ state: 'held' })).toBe(false);
        expect(is_pace_view(null)).toBe(false);
    });
});
