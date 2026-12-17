import { describe, expect, it } from 'vitest';

import { preview_of } from '../workshop/gcode_preview';
import { parse_report } from '../workshop/status_report';

describe('status reply', () => {
    it('reads the idle form with temperatures', () => {
        const report = parse_report('<Idle|MPos:1.0000,2.0000,3.0000|WPos:0.0000,1.0000,2.0000|F:4000.0,100.0|S:12000.00|T:21.5,200.0>\nok\n');
        expect(report).toMatchObject({ state: 'Idle', work_mm: [0, 1, 2], current_feed: null, requested_feed: 4000, override_percent: 100, s_value: 12000 });
        expect(report?.temperatures).toEqual([{ name: 'T', current_c: 21.5, target_c: 200 }]);
    });
    it('reads the moving form with laser and job progress', () => {
        const report = parse_report('<Run|MPos:1,2,3|WPos:1,2,3|F:600.0,900.0,50.0|S:0.8000|L:0.4000|SD:12,40>');
        expect(report).toMatchObject({ current_feed: 600, requested_feed: 900, override_percent: 50, laser_power: 0.4, job: { elapsed_s: 12, percent: 40 } });
    });
    it('keeps a malformed feed field unavailable without touching other fields', () => {
        for (const bad of ['600,,85', '1200', '1,2,3,4', 'x,85', ',85']) {
            const report = parse_report(`<Idle|MPos:1,2,3|F:${bad}|S:5>`);
            expect(report).toMatchObject({ state: 'Idle', machine_mm: [1, 2, 3], s_value: 5, current_feed: null, requested_feed: null, override_percent: null });
        }
        expect(parse_report('<Alarm|MPos:1,2,3>')).toMatchObject({ state: 'Alarm', override_percent: null });
    });
    it('rejects an axis vector with a missing entry instead of shifting columns', () => {
        expect(parse_report('<Idle|MPos:1,,3|WPos:1,2,3>')).toMatchObject({ machine_mm: null, work_mm: [1, 2, 3] });
    });
    it('ignores other text', () => { expect(parse_report('ok')).toBeNull(); });
});

describe('program drawing', () => {
    it('separates rapids from work and measures the work', () => {
        const preview = preview_of('G21 G90\nG0 X10 Y10 Z5\nG1 Z-1 F100\nG1 X30 ; edge\n(note X99)\nG91\nG1 Y5\n');
        expect(preview.paths.map(path => path.is_rapid)).toEqual([true, false]);
        expect(preview.extent).toEqual({ min: [10, 10, -1], max: [30, 15, 5] });
    });
    it('bends arcs and converts inches', () => {
        const preview = preview_of('G20\nG0 X1\nG3 X-1 Y0 I-1 J0\n');
        expect(preview.extent?.max[1]).toBeCloseTo(25.4, 3);
        expect(preview.extent?.min[0]).toBeCloseTo(-25.4, 3);
    });
    it('counts what it cannot draw and leaves offset commands out', () => {
        const preview = preview_of('G92 X50\nG2 X10 R5\n');
        expect(preview.paths).toEqual([]);
        expect(preview.skipped).toBe(1);
    });
});
