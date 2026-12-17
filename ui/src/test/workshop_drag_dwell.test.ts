import { afterEach, describe, expect, it, vi } from 'vitest';
import { Dwell, dwell_zone } from '../three/workshop/drag_dwell';

describe('drag dwell zones', () => {
    it('switches surfaces at the strips and benches at the edges', () => {
        expect(dwell_zone(0.5, 0.05, 'overview', null, 0)).toEqual({ kind: 'level', level: 'wall' });
        expect(dwell_zone(0.5, 0.95, 'surface', null, 0)).toEqual({ kind: 'level', level: 'drawers' });
        expect(dwell_zone(0.5, 0.95, 'wall', null, 0)).toEqual({ kind: 'level', level: 'surface' });
        expect(dwell_zone(0.99, 0.5, 'surface', null, 0)).toEqual({ kind: 'bench', step: 1 });
        expect(dwell_zone(0.5, 0.5, 'surface', null, 0)).toBeNull();
        expect(dwell_zone(0.5, 0.5, 'drawers', 2, 0)).toEqual({ kind: 'drawer', drawer: 2 });
        expect(dwell_zone(0.5, 0.5, 'drawers', 0, 0)).toBeNull();
    });
    it('requires leaving the strip before moving a second level', () => {
        vi.useFakeTimers();
        const run = vi.fn();
        const dwell = new Dwell(run);
        dwell.point(0.5, 0.03, 'drawers', null, 0);
        vi.advanceTimersByTime(400);
        dwell.point(0.5, 0.04, 'surface', null, 0);
        vi.advanceTimersByTime(400);
        expect(run).toHaveBeenCalledTimes(1);
        dwell.point(0.5, 0.5, 'surface', null, 0);
        dwell.point(0.5, 0.04, 'surface', null, 0);
        vi.advanceTimersByTime(400);
        expect(run).toHaveBeenLastCalledWith({ kind: 'level', level: 'wall' });
    });
    afterEach(() => vi.useRealTimers());
    it('waits, runs once for a level and repeats for a bench', () => {
        vi.useFakeTimers();
        const run = vi.fn();
        const dwell = new Dwell(run);
        dwell.update({ kind: 'level', level: 'wall' });
        vi.advanceTimersByTime(340);
        expect(run).not.toHaveBeenCalled();
        dwell.update({ kind: 'level', level: 'wall' });
        vi.advanceTimersByTime(2000);
        expect(run).toHaveBeenCalledTimes(1);
        dwell.update({ kind: 'bench', step: 1 });
        vi.advanceTimersByTime(1100);
        expect(run).toHaveBeenCalledTimes(3);
        dwell.stop();
        vi.advanceTimersByTime(2000);
        expect(run).toHaveBeenCalledTimes(3);
    });
});

describe('a drag over a drawer front when every drawer is shut', () => {
    it('pulls that drawer out after the dwell', () => {
        expect(dwell_zone(0.5, 0.5, 'drawers', 0, -1)).toEqual({ kind: 'drawer', drawer: 0 });
    });
});
