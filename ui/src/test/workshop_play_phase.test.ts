import { describe, expect, it } from 'vitest';
import { next_play_phase } from '../workshop/play_phase';

describe('next_play_phase', () => {
    it('announces the end of a played file once, after it was seen running', () => {
        let step = next_play_phase('none', { kind: 'play' });
        expect(step).toEqual({ phase: 'armed', ended: false });
        step = next_play_phase(step.phase, { kind: 'state', state: 'idle', has_job: false });
        expect(step.phase).toBe('armed');
        step = next_play_phase(step.phase, { kind: 'state', state: 'run', has_job: false });
        expect(step.phase).toBe('running');
        step = next_play_phase(step.phase, { kind: 'state', state: 'idle', has_job: false });
        expect(step).toEqual({ phase: 'none', ended: true });
        expect(next_play_phase(step.phase, { kind: 'state', state: 'idle', has_job: false }).ended).toBe(false);
    });
    it('does not announce for a jog when no file was played', () => {
        const step = next_play_phase('none', { kind: 'state', state: 'run', has_job: false });
        expect(next_play_phase(step.phase, { kind: 'state', state: 'idle', has_job: false }).ended).toBe(false);
    });
    it('drops a refused play on an alarm or a timeout', () => {
        expect(next_play_phase('armed', { kind: 'state', state: 'alarm', has_job: false }).phase).toBe('none');
        expect(next_play_phase('armed', { kind: 'timeout' }).phase).toBe('none');
        expect(next_play_phase('running', { kind: 'state', state: 'alarm', has_job: true }).phase).toBe('none');
    });
    it('keeps following a file that is held and then resumed', () => {
        let step = next_play_phase('running', { kind: 'state', state: 'hold', has_job: true });
        expect(step.phase).toBe('running');
        step = next_play_phase(step.phase, { kind: 'state', state: 'run', has_job: true });
        expect(next_play_phase(step.phase, { kind: 'state', state: 'idle', has_job: false }).ended).toBe(true);
    });
    it('treats the job field as proof the file is running', () => {
        expect(next_play_phase('armed', { kind: 'job_seen' }).phase).toBe('running');
    });
});
